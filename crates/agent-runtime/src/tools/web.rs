//! `web_fetch` — the native agents' web reader (ADR-0059).
//!
//! HTTP(S) `GET` only, no cookies, no credentials (URLs with user info are
//! refused, no auth headers, no proxy), bounded size ([`MAX_BYTES`]) and time
//! ([`TIMEOUT`]). Redirects are **not** followed here: every hop comes back as
//! [`Step::Redirect`] and the caller re-runs the permission check (the
//! project's internet access policy) for the next URL before fetching it.
//!
//! SSRF guard: the host is resolved first and the request is pinned to the
//! checked address; loopback, private, link-local, CGNAT, unique-local and
//! other non-public addresses are refused (the policy check only sees the
//! name, this one sees where it really points). Tests may allow loopback on
//! their own thread only ([`allow_loopback_for_tests`]).
//!
//! HTML is reduced to readable text (scripts / styles dropped, links kept as
//! `text [href]`, entities decoded); other text types are returned as is;
//! binary content is refused.

use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;
use std::time::Duration;

use orkestr_security::permissions::network::is_non_public_ip;
use regex::Regex;

use super::ToolError;

/// Max response body read (bytes); the rest is cut off.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
/// Max redirects followed (each re-checked by the caller).
pub const MAX_REDIRECTS: usize = 5;
/// Per-request timeout.
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// Default / max characters of text returned to the model.
pub const DEFAULT_CHARS: usize = 30_000;
/// Upper bound of `max_chars`.
pub const MAX_CHARS: usize = 100_000;

#[cfg(test)]
thread_local! {
    static ALLOW_LOOPBACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test-only: lets this thread's fetches reach loopback (127.0.0.0/8, ::1)
/// so tests can use a local server. Private / link-local stay refused.
#[cfg(test)]
pub(crate) fn allow_loopback_for_tests(on: bool) {
    ALLOW_LOOPBACK.with(|c| c.set(on));
}

fn loopback_allowed() -> bool {
    #[cfg(test)]
    {
        ALLOW_LOOPBACK.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        false
    }
}

/// A fetched page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// Final URL.
    pub url: String,
    /// HTTP status.
    pub status: u16,
    /// Content type (without parameters).
    pub content_type: String,
    /// Readable text.
    pub text: String,
    /// The body was larger than [`MAX_BYTES`].
    pub truncated: bool,
    /// Bytes read.
    pub bytes: usize,
}

/// One hop of a fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The server redirects to this absolute URL (not followed yet).
    Redirect(String),
    /// The page.
    Page(Page),
}

/// Validates a URL for fetching: http(s), a host, no user info.
pub fn parse_url(raw: &str) -> Result<reqwest::Url, ToolError> {
    let u = reqwest::Url::parse(raw.trim()).map_err(|e| ToolError::new(format!("invalid URL: {e}")))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(ToolError::new("only http:// and https:// URLs can be fetched"));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(ToolError::new("URLs with credentials (user:password@) are not fetched"));
    }
    if u.host_str().is_none_or(str::is_empty) {
        return Err(ToolError::new("the URL has no host"));
    }
    Ok(u)
}

/// The URL for logs: no query / fragment (they may carry tokens), redacted.
#[must_use]
pub fn log_url(u: &reqwest::Url) -> String {
    let mut c = u.clone();
    c.set_query(None);
    c.set_fragment(None);
    orkestr_security::redact::redact(c.as_str())
}

fn address_allowed(ip: IpAddr) -> bool {
    !is_non_public_ip(ip) || (loopback_allowed() && ip.is_loopback())
}

/// Resolves the URL's host and returns the address to connect to; refuses
/// names that resolve to any non-public address.
pub async fn resolve_public(u: &reqwest::Url) -> Result<SocketAddr, ToolError> {
    let port = u.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> = match u.host() {
        Some(url::Host::Ipv4(ip)) => vec![SocketAddr::new(IpAddr::V4(ip), port)],
        Some(url::Host::Ipv6(ip)) => vec![SocketAddr::new(IpAddr::V6(ip), port)],
        Some(url::Host::Domain(d)) => tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((d, port)))
            .await
            .map_err(|_| ToolError::new(format!("resolving {d} timed out")))?
            .map_err(|e| ToolError::new(format!("could not resolve {d}: {e}")))?
            .collect(),
        None => return Err(ToolError::new("the URL has no host")),
    };
    if addrs.is_empty() {
        return Err(ToolError::new("the host has no address"));
    }
    if let Some(bad) = addrs.iter().find(|a| !address_allowed(a.ip())) {
        return Err(ToolError::new(format!(
            "refused: {} points to a local or private network address ({}); web_fetch only reads public websites",
            u.host_str().unwrap_or_default(),
            bad.ip()
        )));
    }
    Ok(addrs[0])
}

fn is_textual(ct: &str) -> bool {
    ct.is_empty()
        || ct.starts_with("text/")
        || ct.ends_with("+json")
        || ct.ends_with("+xml")
        || matches!(
            ct,
            "application/json"
                | "application/xml"
                | "application/xhtml+xml"
                | "application/javascript"
                | "application/x-yaml"
                | "application/yaml"
                | "application/toml"
        )
}

/// Fetches one hop (`GET`, no redirect following).
pub async fn fetch_once(raw: &str) -> Result<Step, ToolError> {
    let u = parse_url(raw)?;
    let addr = resolve_public(&u).await?;
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .connect_timeout(Duration::from_secs(10))
        .no_proxy()
        .user_agent(concat!("Orkestr-web_fetch/", env!("CARGO_PKG_VERSION")));
    if let Some(url::Host::Domain(d)) = u.host() {
        // Pin the connection to the checked address (no second DNS answer).
        builder = builder.resolve(d, addr);
    }
    let client = builder.build().map_err(|e| ToolError::new(format!("HTTP client: {e}")))?;
    tracing::debug!(url = %log_url(&u), "web_fetch");
    let mut resp = client
        .get(u.clone())
        .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml,text/plain,application/json;q=0.9,*/*;q=0.5")
        .send()
        .await
        .map_err(|e| ToolError::new(format!("request to {} failed: {}", log_url(&u), error_chain(e))))?;
    let status = resp.status();
    if status.is_redirection() {
        let loc = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| ToolError::new(format!("HTTP {status} without a Location header")))?;
        let next = u.join(loc).map_err(|e| ToolError::new(format!("invalid redirect target: {e}")))?;
        return Ok(Step::Redirect(next.to_string()));
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or_default().trim().to_ascii_lowercase())
        .unwrap_or_default();
    if !is_textual(&content_type) {
        return Err(ToolError::new(format!(
            "{} returned `{content_type}` content; web_fetch only reads text pages",
            log_url(&u)
        )));
    }
    let mut body: Vec<u8> = Vec::new();
    let mut truncated = false;
    while let Some(chunk) =
        resp.chunk().await.map_err(|e| ToolError::new(format!("reading {} failed: {}", log_url(&u), error_chain(e))))?
    {
        let room = MAX_BYTES.saturating_sub(body.len());
        if chunk.len() > room {
            body.extend_from_slice(&chunk[..room]);
            truncated = true;
            break;
        }
        body.extend_from_slice(&chunk);
    }
    let raw_text = String::from_utf8_lossy(&body);
    let html = content_type.contains("html") || (content_type.is_empty() && looks_like_html(&raw_text));
    let text = if html { html_to_text(&raw_text) } else { raw_text.into_owned() };
    Ok(Step::Page(Page {
        url: u.to_string(),
        status: status.as_u16(),
        content_type,
        text,
        truncated,
        bytes: body.len(),
    }))
}

/// The error with its causes (`error sending request: … : connection refused`),
/// without the URL (it may carry a token in its query).
fn error_chain(e: reqwest::Error) -> String {
    let e = e.without_url();
    let mut out = e.to_string();
    let mut src = std::error::Error::source(&e);
    while let Some(s) = src {
        out.push_str(": ");
        out.push_str(&s.to_string());
        src = s.source();
    }
    orkestr_security::redact::redact(&out)
}

fn looks_like_html(s: &str) -> bool {
    let head: String = s.chars().take(512).collect::<String>().to_ascii_lowercase();
    head.contains("<html") || head.contains("<!doctype html")
}

struct Re {
    drop: Vec<Regex>,
    comment: Regex,
    title: Regex,
    link: Regex,
    li: Regex,
    block: Regex,
    tag: Regex,
    entity: Regex,
    spaces: Regex,
}

fn re() -> &'static Re {
    static R: OnceLock<Re> = OnceLock::new();
    R.get_or_init(|| {
        let r = |p: &str| Regex::new(p).expect("static regex");
        Re {
            drop: ["script", "style", "noscript", "svg", "template", "iframe", "head"]
                .iter()
                .map(|t| r(&format!(r"(?is)<{t}\b[^>]*>.*?</{t}\s*>")))
                .collect(),
            comment: r(r"(?s)<!--.*?-->"),
            title: r(r"(?is)<title\b[^>]*>(.*?)</title\s*>"),
            link: r(r#"(?is)<a\b[^>]*?\bhref\s*=\s*["']([^"']+)["'][^>]*>(.*?)</a\s*>"#),
            li: r(r"(?i)<li\b[^>]*>"),
            block: r(r"(?i)</?(p|div|br|tr|h[1-6]|section|article|header|footer|nav|ul|ol|table|pre|blockquote|hr|main|aside|dd|dt|figure|figcaption)\b[^>]*>"),
            tag: r(r"(?s)<[^>]*>"),
            entity: r(r"&(#[0-9]{1,7}|#[xX][0-9a-fA-F]{1,6}|[a-zA-Z]{2,8});"),
            spaces: r(r"[ \t\u{a0}]+"),
        }
    })
}

fn decode_entity(e: &str) -> Option<String> {
    let named = match e {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "laquo" => "«",
        "raquo" => "»",
        "copy" => "©",
        "reg" => "®",
        "rsquo" | "lsquo" => "'",
        "rdquo" | "ldquo" => "\"",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_owned());
    }
    let n = if let Some(h) = e.strip_prefix("#x").or_else(|| e.strip_prefix("#X")) {
        u32::from_str_radix(h, 16).ok()?
    } else {
        e.strip_prefix('#')?.parse().ok()?
    };
    char::from_u32(n).map(String::from)
}

/// Reduces HTML to readable text.
#[must_use]
pub fn html_to_text(html: &str) -> String {
    let r = re();
    let title = r.title.captures(html).map(|c| c[1].trim().to_owned()).filter(|t| !t.is_empty());
    let mut s = r.comment.replace_all(html, "").into_owned();
    for d in &r.drop {
        s = d.replace_all(&s, "\n").into_owned();
    }
    s = r
        .link
        .replace_all(&s, |c: &regex::Captures<'_>| {
            let href = &c[1];
            let text = r.tag.replace_all(&c[2], "");
            let text = text.trim();
            if href.starts_with('#') || href.to_ascii_lowercase().starts_with("javascript:") {
                text.to_owned()
            } else if text.is_empty() {
                format!("[{href}]")
            } else {
                format!("{text} [{href}]")
            }
        })
        .into_owned();
    s = r.li.replace_all(&s, "\n- ").into_owned();
    s = r.block.replace_all(&s, "\n").into_owned();
    s = r.tag.replace_all(&s, "").into_owned();
    s = r
        .entity
        .replace_all(&s, |c: &regex::Captures<'_>| decode_entity(&c[1]).unwrap_or_else(|| c[0].to_owned()))
        .into_owned();
    let mut out = String::new();
    if let Some(t) = title {
        out.push_str("# ");
        out.push_str(&r.entity.replace_all(&t, |c: &regex::Captures<'_>| decode_entity(&c[1]).unwrap_or_default()));
        out.push_str("\n\n");
    }
    let mut blank = false;
    for line in s.lines() {
        let l = r.spaces.replace_all(line, " ");
        let l = l.trim();
        if l.is_empty() {
            if !blank && !out.is_empty() {
                out.push('\n');
            }
            blank = true;
        } else {
            out.push_str(l);
            out.push('\n');
            blank = false;
        }
    }
    out.trim().to_owned()
}

/// What the model sees for a page.
#[must_use]
pub fn render(page: &Page, max_chars: usize, redirects: &[String]) -> String {
    let mut head = format!("URL: {}\nStatus: {}\nContent-Type: {}\n", page.url, page.status, page.content_type);
    if !redirects.is_empty() {
        head.push_str(&format!("Redirected from: {}\n", redirects.join(" → ")));
    }
    if page.truncated {
        head.push_str(&format!(
            "Note: the response was larger than {} MB; only its beginning was read.\n",
            MAX_BYTES / (1024 * 1024)
        ));
    }
    let n = page.text.chars().count();
    let body = if n > max_chars {
        format!(
            "{}\n… [{} more characters not shown; fetch a more specific page or raise max_chars]",
            page.text.chars().take(max_chars).collect::<String>(),
            n - max_chars
        )
    } else {
        page.text.clone()
    };
    format!("{head}\n{body}")
}

/// A tiny local HTTP/1.1 server for tests (loopback only).
#[cfg(test)]
pub(crate) mod test_server {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Starts a server on 127.0.0.1 and returns its base URL. Routes:
    /// `/page` (HTML), `/r` (302 → `/page`), `/out` (302 → `http://localhost:<port>/page`),
    /// `/big` (3 MB text), `/bin` (binary), anything else 404.
    pub(crate) async fn start() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 1024];
                    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        match sock.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let req = String::from_utf8_lossy(&buf).into_owned();
                    let path = req.split_whitespace().nth(1).unwrap_or("/").to_owned();
                    let (status, ctype, extra, body): (&str, &str, String, Vec<u8>) = match path.as_str() {
                        "/page" => (
                            "200 OK",
                            "text/html; charset=utf-8",
                            String::new(),
                            b"<html><head><title>go2rtc docs</title><script>x()</script></head><body><h1>Streams</h1><p>RTSP &amp; WebRTC</p></body></html>".to_vec(),
                        ),
                        "/r" => ("302 Found", "text/plain", "Location: /page\r\n".into(), Vec::new()),
                        "/out" => (
                            "302 Found",
                            "text/plain",
                            format!("Location: http://localhost:{port}/page\r\n"),
                            Vec::new(),
                        ),
                        "/big" => ("200 OK", "text/plain", String::new(), vec![b'a'; 3 * 1024 * 1024]),
                        "/bin" => ("200 OK", "application/octet-stream", String::new(), vec![0u8; 16]),
                        _ => ("404 Not Found", "text/plain", String::new(), b"missing".to_vec()),
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all(head.as_bytes()).await;
                    let _ = sock.write_all(&body).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        format!("http://127.0.0.1:{port}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fetches_text_caps_size_and_guards_against_ssrf() {
        let base = test_server::start().await;
        // Without the test override loopback is refused (SSRF guard).
        allow_loopback_for_tests(false);
        let e = fetch_once(&format!("{base}/page")).await.unwrap_err();
        assert!(e.message.contains("local or private"), "{e}");
        // Private / link-local addresses are refused even with the override.
        allow_loopback_for_tests(true);
        for u in [
            "http://10.0.0.1/",
            "http://169.254.169.254/latest/meta-data",
            "http://192.168.1.1/",
            "http://[::ffff:10.0.0.1]/",
        ] {
            assert!(fetch_once(u).await.unwrap_err().message.contains("local or private"), "{u}");
        }
        // A page: HTML reduced to text.
        let Step::Page(p) = fetch_once(&format!("{base}/page")).await.unwrap() else { panic!("page") };
        assert_eq!((p.status, p.content_type.as_str()), (200, "text/html"));
        assert!(
            p.text.contains("# go2rtc docs") && p.text.contains("RTSP & WebRTC") && !p.text.contains("x()"),
            "{}",
            p.text
        );
        // Redirects are returned, not followed (the caller re-checks the next hop).
        assert_eq!(fetch_once(&format!("{base}/r")).await.unwrap(), Step::Redirect(format!("{base}/page")));
        // Size cap.
        let Step::Page(big) = fetch_once(&format!("{base}/big")).await.unwrap() else { panic!("big") };
        assert!(big.truncated);
        assert_eq!(big.bytes, MAX_BYTES);
        // Binary content is refused.
        assert!(fetch_once(&format!("{base}/bin")).await.unwrap_err().message.contains("octet-stream"));
        allow_loopback_for_tests(false);
    }

    #[test]
    fn html_becomes_readable_text() {
        let html = r#"<!doctype html><html><head><title>go2rtc &amp; WebRTC</title><style>.x{}</style></head>
            <body><script>alert(1)</script><!-- hidden --><h1>Ultimate camera streaming</h1>
            <p>Supports <b>RTSP</b>,&nbsp;WebRTC &#8212; and <a href="https://github.com/AlexxIT/go2rtc">the repo</a>.</p>
            <ul><li>one</li><li>two &#x263A;</li></ul></body></html>"#;
        let t = html_to_text(html);
        assert!(t.starts_with("# go2rtc & WebRTC"), "{t}");
        assert!(t.contains("Ultimate camera streaming"));
        assert!(t.contains("Supports RTSP, WebRTC — and the repo [https://github.com/AlexxIT/go2rtc]."), "{t}");
        assert!(t.contains("- one") && t.contains("- two ☺"), "{t}");
        assert!(!t.contains("alert") && !t.contains("hidden") && !t.contains(".x{}"), "{t}");
    }

    #[test]
    fn url_validation() {
        assert!(parse_url("https://github.com/x").is_ok());
        assert!(parse_url("ftp://x.org/a").is_err());
        assert!(parse_url("file:///etc/passwd").is_err());
        assert!(parse_url("https://user:pw@github.com/").is_err());
        assert!(parse_url("not a url").is_err());
        let u = parse_url("https://example.org/a?token=secret#f").unwrap();
        assert_eq!(log_url(&u), "https://example.org/a");
    }

    #[test]
    fn rendering_caps_text() {
        let p = Page {
            url: "https://x.org/".into(),
            status: 200,
            content_type: "text/plain".into(),
            text: "a".repeat(50),
            truncated: true,
            bytes: 50,
        };
        let r = render(&p, 10, &["http://x.org/".into()]);
        assert!(r.contains("40 more characters") && r.contains("Redirected from") && r.contains("only its beginning"));
    }
}
