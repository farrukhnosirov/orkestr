//! `orkestr-module` URI scheme: UI files of installed external modules
//! (Orkestr 2.0, stage 4; `orkestr-module-host`).
//!
//! `http://orkestr-module.localhost/<moduleId>/<path>` (Windows / Android) or
//! `orkestr-module://localhost/<moduleId>/<path>` (elsewhere) serves
//! `<data_dir>/modules/<moduleId>/pkg/ui/<path>` — the layout written by
//! `orkestr_module_host::host` — read-only, GET only, confined to that folder
//! (no `..`, no backslashes, no drive letters, no links out of it).
//!
//! Every response carries a per-module CSP: scripts, styles, images and fonts
//! only from that module's own path, no inline scripts, no network
//! (`connect-src 'none'`), no frames, no forms, plus `sandbox allow-scripts`
//! so the page is sandboxed even if it were loaded without the iframe
//! attribute. The iframe itself is `sandbox="allow-scripts"` (opaque origin:
//! no Tauri IPC, no app storage); data flows only through the postMessage
//! bridge (`src/features/moduleHost`).

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tauri::http::{header, Request, Response, StatusCode};

/// Scheme name (also in `tauri.conf.json` `frame-src`).
pub const SCHEME: &str = "orkestr-module";
/// Max served file size.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// `<data_dir>/modules` of this installation (resolved once).
fn modules_root() -> Option<&'static Path> {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    ROOT.get_or_init(|| orkestr_platform::Paths::resolve().ok().map(|p| p.data_dir.join("modules"))).as_deref()
}

/// Base URL of a module's files (also its CSP source).
#[must_use]
pub fn base_url(module_id: &str) -> String {
    if cfg!(any(windows, target_os = "android")) {
        format!("http://{SCHEME}.localhost/{module_id}/")
    } else {
        format!("{SCHEME}://localhost/{module_id}/")
    }
}

/// CSP of a module page.
#[must_use]
pub fn module_csp(module_id: &str) -> String {
    let base = base_url(module_id);
    format!(
        "default-src 'none'; script-src {base}; style-src {base} 'unsafe-inline'; img-src {base} data: blob:; \
         font-src {base} data:; media-src {base} data: blob:; connect-src 'none'; frame-src 'none'; \
         worker-src 'none'; object-src 'none'; form-action 'none'; base-uri 'none'; sandbox allow-scripts"
    )
}

fn valid_module_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    id.len() <= 128
        && parts.len() >= 2
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Splits `/<id>/<path>` into the module id and safe path segments.
fn parse_path(raw: &str) -> Option<(String, Vec<String>)> {
    let mut parts = raw.trim_start_matches('/').split('/');
    let id = percent_decode(parts.next()?)?;
    if !valid_module_id(&id) {
        return None;
    }
    let mut segs = Vec::new();
    for p in parts {
        let seg = percent_decode(p)?;
        let bad = seg.is_empty()
            || seg == "."
            || seg == ".."
            || seg.contains(['/', '\\', ':'])
            || seg.chars().any(char::is_control)
            || seg.ends_with(['.', ' ']);
        if bad {
            return None;
        }
        segs.push(seg);
    }
    (!segs.is_empty() && segs.len() <= 32).then_some((id, segs))
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("wasm") => "application/wasm",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Resolves a request path to a file under `root/<id>/pkg/ui`.
fn resolve(root: &Path, raw_path: &str) -> Option<(String, PathBuf)> {
    let (id, segs) = parse_path(raw_path)?;
    let ui = root.join(&id).join("pkg").join("ui");
    let file = segs.iter().fold(ui.clone(), |p, s| p.join(s));
    // Defence in depth against links: the real path must stay inside `ui/`.
    let (real_ui, real_file) = (ui.canonicalize().ok()?, file.canonicalize().ok()?);
    (real_file.starts_with(&real_ui) && real_file.is_file()).then_some((id, real_file))
}

/// Serves one request from `root` (`<data_dir>/modules`).
#[must_use]
pub fn serve_from(root: Option<&Path>, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let found = (request.method() == tauri::http::Method::GET)
        .then(|| root.and_then(|r| resolve(r, request.uri().path())))
        .flatten()
        .and_then(|(id, file)| {
            let len = std::fs::metadata(&file).ok()?.len();
            (len <= MAX_FILE_BYTES).then(|| std::fs::read(&file).ok().map(|b| (id, file, b))).flatten()
        });
    let builder = Response::builder()
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::REFERRER_POLICY, "no-referrer");
    let response = match found {
        Some((id, file, bytes)) => builder
            .status(StatusCode::OK)
            .header(header::CONTENT_SECURITY_POLICY, module_csp(&id))
            // The sandboxed page has an opaque origin, so its CORS-mode loads
            // (fonts, `type="module"` scripts) need this; UI files are public.
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::CONTENT_TYPE, content_type(&file))
            .body(Cow::Owned(bytes)),
        None => builder
            .status(StatusCode::NOT_FOUND)
            .header(header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox")
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(Cow::Borrowed(&b"module file not found"[..])),
    };
    response.unwrap_or_else(|_| Response::new(Cow::Borrowed(&b""[..])))
}

/// Serves one request of the scheme.
#[must_use]
pub fn serve(request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    serve_from(modules_root(), request)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(path: &str) -> Request<Vec<u8>> {
        Request::builder().uri(format!("http://orkestr-module.localhost{path}")).body(Vec::new()).unwrap()
    }

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let ui = dir.path().join("acme.hello/pkg/ui");
        std::fs::create_dir_all(ui.join("js")).unwrap();
        std::fs::write(ui.join("index.html"), "<p>hi</p>").unwrap();
        std::fs::write(ui.join("js/app.js"), "console.log(1)").unwrap();
        std::fs::write(dir.path().join("acme.hello/pkg/secret.txt"), "backend file").unwrap();
        std::fs::create_dir_all(dir.path().join("acme.other/pkg/ui")).unwrap();
        std::fs::write(dir.path().join("acme.other/pkg/ui/x.html"), "other").unwrap();
        dir
    }

    #[test]
    fn serves_ui_files_with_the_module_csp() {
        let dir = fixture();
        let r = serve_from(Some(dir.path()), &get("/acme.hello/index.html"));
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.body().as_ref(), b"<p>hi</p>");
        let csp = r.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(csp.contains(&format!("script-src {}", base_url("acme.hello"))));
        assert!(csp.contains("connect-src 'none'") && csp.ends_with("sandbox allow-scripts"));
        let script = csp.split(';').find(|d| d.trim().starts_with("script-src")).unwrap();
        assert!(!script.contains("unsafe"), "no inline / eval scripts: {script}");
        let js = serve_from(Some(dir.path()), &get("/acme.hello/js/app.js"));
        assert_eq!(js.headers()[header::CONTENT_TYPE], "text/javascript; charset=utf-8");
    }

    #[test]
    fn refuses_escapes_and_other_requests() {
        let dir = fixture();
        for bad in [
            "/acme.hello/../acme.hello/pkg/secret.txt",
            "/acme.hello/%2e%2e/secret.txt",
            "/acme.hello/..%2fsecret.txt",
            "/acme.hello/..%5csecret.txt",
            "/acme.hello/C:%2fWindows",
            "/acme.hello/",
            "/acme.hello",
            "/ACME.hello/index.html",
            "/acme.hello/missing.html",
            "/acme.hello/js",
            "/../index.html",
            "/hello/index.html",
        ] {
            assert_eq!(serve_from(Some(dir.path()), &get(bad)).status(), StatusCode::NOT_FOUND, "{bad}");
        }
        let post = Request::builder()
            .method("POST")
            .uri("http://orkestr-module.localhost/acme.hello/index.html")
            .body(Vec::new())
            .unwrap();
        assert_eq!(serve_from(Some(dir.path()), &post).status(), StatusCode::NOT_FOUND);
        assert_eq!(serve_from(None, &get("/acme.hello/index.html")).status(), StatusCode::NOT_FOUND);
    }
}
