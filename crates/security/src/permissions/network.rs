//! Agent internet access policy (ADR-0059).
//!
//! Every project has a [`NetworkPolicy`] (`Off` by default). For agent and
//! Manager checks of [`Capability::Network`](orkestr_domain::Capability)
//! where **no explicit permission rule matches**, the policy decides instead
//! of the approval-mode default:
//!
//! | target                         | Off  | Ask                        | Allowlist                 | All   |
//! |--------------------------------|------|----------------------------|---------------------------|-------|
//! | web page (`Url`, public host)  | Deny | Allow if remembered, else Ask | Allow if listed, else Deny | Allow |
//! | web page on a local/private host | Deny | Ask (Allow if remembered) | Allow only if listed      | Ask   |
//! | web search (query, no domain)  | Deny | Ask                        | Deny                      | Allow |
//! | MCP tool / shell network use   | Deny | Ask                        | Ask                       | Ask   |
//!
//! Shell commands that use the network (curl, `git push`, publish, ssh …)
//! and MCP tools are never auto-allowed by the policy (they can upload or
//! change remote state); the dangerous-action guard still classifies them.
//! Explicit rules (any scope) keep precedence over the policy.

use std::net::IpAddr;

use orkestr_domain::{NetworkAccessMode, NetworkPolicy, PermissionEffect};

use super::engine::Resource;

/// Resource prefix of a web search query (`Resource::Other`).
pub const WEB_SEARCH_PREFIX: &str = "websearch:";
/// Where the user changes the policy (named in denial messages).
pub const SETTINGS_PATH: &str = "Settings → Security & permissions → Agent internet access";
/// Max domains of one policy.
pub const MAX_DOMAINS: usize = 200;
/// Max length of one domain entry.
pub const MAX_DOMAIN_LEN: usize = 253;

/// Deny code: internet access is Off.
pub const CODE_OFF: &str = "network_off";
/// Deny code: the host is not on the allowlist.
pub const CODE_NOT_ALLOWLISTED: &str = "network_not_allowlisted";
/// Deny code: web search in Allowlist mode.
pub const CODE_SEARCH_ALLOWLIST: &str = "network_search_allowlist";
/// Deny code: not an http(s) URL with a host.
pub const CODE_INVALID_URL: &str = "network_invalid_url";
/// Ask code: a web request in Ask mode (the domain can be remembered).
pub const CODE_ASK: &str = "network_ask";
/// Ask code: a local / private host.
pub const CODE_PRIVATE: &str = "network_private";

/// What a network check is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetTarget {
    /// A web page: the URL's host (`None` = not an http(s) URL with a host).
    Url(Option<String>),
    /// A web search query.
    Search,
    /// An MCP tool or another capability-level network use.
    Tool,
    /// A shell command / git operation that uses the network.
    Command,
}

/// Classifies the resource of a `Network` check.
#[must_use]
pub fn classify(resource: &Resource) -> NetTarget {
    match resource {
        Resource::Url { url } => NetTarget::Url(url_host(url)),
        Resource::Other { value } if value.starts_with(WEB_SEARCH_PREFIX) => NetTarget::Search,
        Resource::Command { .. } | Resource::Git { .. } => NetTarget::Command,
        _ => NetTarget::Tool,
    }
}

/// The host of an `http`/`https` URL (WHATWG parsing, lowercase, no
/// trailing dot; IPv6 without brackets). `None` for anything else.
#[must_use]
pub fn url_host(raw: &str) -> Option<String> {
    let u = url::Url::parse(raw.trim()).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let host = match u.host()? {
        url::Host::Domain(d) => d.trim_end_matches('.').to_ascii_lowercase(),
        url::Host::Ipv4(ip) => ip.to_string(),
        url::Host::Ipv6(ip) => ip.to_string(),
    };
    (!host.is_empty()).then_some(host)
}

/// Whether `ip` is not a public internet address (loopback, private,
/// link-local, CGNAT, unique-local, multicast, unspecified, documentation…).
#[must_use]
pub fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1])) // CGNAT 100.64/10
                || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF protocol assignments
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // benchmarking
                || o[0] >= 240 // reserved
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_non_public_ip(IpAddr::V4(v4));
            }
            let s = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local fc00::/7
                || (s[0] & 0xffc0) == 0xfe80 // link-local fe80::/10
                || (s[0] & 0xffc0) == 0xfec0 // site-local (deprecated)
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || (s[0] == 0x0064 && s[1] == 0xff9b) // NAT64 (may embed a private v4)
                || (s[0] == 0 && s[1] == 0 && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0)
            // v4-compatible
        }
    }
}

/// Whether a host names this machine or the local network by itself (an IP
/// literal that is not public, `localhost`, `*.local`, `*.internal`, a
/// single-label name). DNS names resolving to private addresses are caught
/// by the native `web_fetch` after resolution.
#[must_use]
pub fn is_local_host(host: &str) -> bool {
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        return is_non_public_ip(ip);
    }
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h.ends_with(".internal")
        || h.ends_with(".lan")
        || h.ends_with(".home.arpa")
        || !h.contains('.')
}

/// Normalizes one allowlist entry: `GitHub.com`, `https://github.com/x`,
/// `*.githubusercontent.com`, `go2rtc.org:443` → lowercase host or
/// `*.suffix`. IDN names become punycode.
pub fn normalize_domain(entry: &str) -> Result<String, String> {
    let e = entry.trim();
    if e.is_empty() {
        return Err("a domain must not be empty".into());
    }
    if e.len() > MAX_DOMAIN_LEN {
        return Err(format!("domain `{}` is too long (max {MAX_DOMAIN_LEN})", e.chars().take(40).collect::<String>()));
    }
    let (wild, rest) = match e.strip_prefix("*.") {
        Some(r) => (true, r),
        None => (false, e),
    };
    if rest.contains('*') {
        return Err(format!("`{e}`: a wildcard is only allowed as a leading `*.` (e.g. `*.example.com`)"));
    }
    let with_scheme = if rest.contains("://") { rest.to_owned() } else { format!("https://{rest}") };
    let host = url_host(&with_scheme).ok_or_else(|| format!("`{e}` is not a valid domain"))?;
    if wild && host.parse::<IpAddr>().is_ok() {
        return Err(format!("`{e}`: a wildcard cannot be combined with an IP address"));
    }
    if wild && !host.contains('.') {
        return Err(format!("`{e}`: a wildcard needs at least two labels (e.g. `*.example.com`)"));
    }
    Ok(if wild { format!("*.{host}") } else { host })
}

/// Validates a policy: normalized, deduplicated, bounded domains.
pub fn normalize_policy(p: NetworkPolicy) -> Result<NetworkPolicy, String> {
    if p.domains.len() > MAX_DOMAINS {
        return Err(format!("at most {MAX_DOMAINS} domains"));
    }
    let mut domains: Vec<String> = Vec::with_capacity(p.domains.len());
    for d in &p.domains {
        let n = normalize_domain(d)?;
        if !domains.contains(&n) {
            domains.push(n);
        }
    }
    Ok(NetworkPolicy { mode: p.mode, domains })
}

/// Whether `host` matches an entry (`example.com` = that host only,
/// `*.example.com` = any subdomain of it, not the apex).
#[must_use]
pub fn host_matches(pattern: &str, host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    match pattern.strip_prefix("*.") {
        Some(suffix) => host.len() > suffix.len() + 1 && host.ends_with(&format!(".{suffix}")),
        None => host == pattern,
    }
}

/// Whether the policy lists `host`.
#[must_use]
pub fn policy_lists(policy: &NetworkPolicy, host: &str) -> bool {
    policy.domains.iter().any(|d| host_matches(d, host))
}

/// The policy's verdict for a target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyOutcome {
    /// Effect.
    pub effect: PermissionEffect,
    /// Machine code (Deny / Ask).
    pub code: &'static str,
    /// Message for the model and the approval card (actionable).
    pub message: String,
}

fn outcome(effect: PermissionEffect, code: &'static str, message: String) -> PolicyOutcome {
    PolicyOutcome { effect, code, message }
}

fn how_to_enable() -> String {
    format!(
        "The user can change it in {SETTINGS_PATH}, or the AI manager can ask the user for it with \
         request_network_access."
    )
}

/// Message of `Off`.
#[must_use]
pub fn off_message() -> String {
    format!(
        "Internet access for this project's agents is Off. {} Do not retry web tools in this task; \
         say in your result what you could not verify online.",
        how_to_enable()
    )
}

/// Evaluates the policy for a target.
#[must_use]
pub fn evaluate(policy: &NetworkPolicy, target: &NetTarget) -> PolicyOutcome {
    use NetworkAccessMode as M;
    use PermissionEffect as E;
    if policy.mode == M::Off {
        let message = match target {
            NetTarget::Command => format!(
                "The command uses the network, and internet access for this project's agents is Off. {}",
                how_to_enable()
            ),
            _ => off_message(),
        };
        return outcome(E::Deny, CODE_OFF, message);
    }
    match target {
        NetTarget::Url(None) => match policy.mode {
            M::Ask => outcome(E::Ask, CODE_ASK, "a web request without an http(s) host needs approval".into()),
            _ => outcome(
                E::Deny,
                CODE_INVALID_URL,
                "only http:// and https:// URLs with a host name can be fetched".into(),
            ),
        },
        NetTarget::Url(Some(host)) => {
            let listed = policy_lists(policy, host);
            let local = is_local_host(host);
            match policy.mode {
                M::Off => unreachable!("handled above"),
                M::Ask if listed => outcome(E::Allow, "", String::new()),
                M::Ask if local => outcome(
                    E::Ask,
                    CODE_PRIVATE,
                    format!("`{host}` is on this computer or the local network (internet access: Ask)"),
                ),
                M::Ask => outcome(
                    E::Ask,
                    CODE_ASK,
                    format!("`{host}` is not yet allowed for this project's agents (internet access: Ask)"),
                ),
                M::Allowlist if listed => outcome(E::Allow, "", String::new()),
                M::Allowlist => {
                    let shown: Vec<&str> = policy.domains.iter().take(12).map(String::as_str).collect();
                    let list = if shown.is_empty() { "the list is empty".to_owned() } else { shown.join(", ") };
                    outcome(
                        E::Deny,
                        CODE_NOT_ALLOWLISTED,
                        format!(
                            "`{host}` is not on this project's internet allowlist ({list}). {} \
                             (domains: [\"{host}\"]).",
                            how_to_enable().trim_end_matches('.')
                        ),
                    )
                }
                M::All if local => outcome(
                    E::Ask,
                    CODE_PRIVATE,
                    format!(
                        "`{host}` is on this computer or the local network; internet access `All` covers public sites only"
                    ),
                ),
                M::All => outcome(E::Allow, "", String::new()),
            }
        }
        NetTarget::Search => match policy.mode {
            M::All => outcome(E::Allow, "", String::new()),
            M::Ask => outcome(E::Ask, CODE_ASK, "web search (internet access: Ask)".into()),
            _ => outcome(
                E::Deny,
                CODE_SEARCH_ALLOWLIST,
                format!(
                    "Web search is not available while this project's internet access is limited to an allowlist \
                     (a search has no domain). Fetch pages of the allowed domains ({}) directly. {}",
                    policy.domains.iter().take(12).cloned().collect::<Vec<_>>().join(", "),
                    how_to_enable()
                ),
            ),
        },
        NetTarget::Tool | NetTarget::Command => outcome(
            E::Ask,
            "network",
            match target {
                NetTarget::Command => "the command uses the network (Network requires approval)".into(),
                _ => "this tool may use the network (Network requires approval)".into(),
            },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pol(mode: NetworkAccessMode, domains: &[&str]) -> NetworkPolicy {
        NetworkPolicy { mode, domains: domains.iter().map(|d| (*d).to_owned()).collect() }
    }

    #[test]
    fn hosts_and_normalization() {
        assert_eq!(url_host("https://GitHub.com./AlexxIT/go2rtc?x#y").as_deref(), Some("github.com"));
        assert_eq!(url_host("http://user:pw@go2rtc.org:8080/x").as_deref(), Some("go2rtc.org"));
        assert_eq!(url_host("http://[::1]:80/").as_deref(), Some("::1"));
        assert_eq!(url_host("file:///etc/passwd"), None);
        assert_eq!(url_host("go2rtc best practices"), None);
        // WHATWG: the host is evil.com, not github.com.
        assert_eq!(url_host("https://github.com%2F@evil.com/").as_deref(), Some("evil.com"));
        assert_eq!(url_host("https://github.com\\@evil.com/").as_deref(), Some("github.com"));
        assert_eq!(normalize_domain(" GitHub.com ").unwrap(), "github.com");
        assert_eq!(normalize_domain("https://go2rtc.org/docs").unwrap(), "go2rtc.org");
        assert_eq!(normalize_domain("*.GitHubUserContent.com").unwrap(), "*.githubusercontent.com");
        assert_eq!(normalize_domain("пример.рф").unwrap(), "xn--e1afmkfd.xn--p1ai");
        for bad in ["", "*", "*.com", "a.*.com", "git hub.com", "*.10.0.0.1"] {
            assert!(normalize_domain(bad).is_err(), "{bad}");
        }
        let p = normalize_policy(pol(NetworkAccessMode::Allowlist, &["github.com", "GITHUB.COM", "*.x.org"])).unwrap();
        assert_eq!(p.domains, vec!["github.com".to_owned(), "*.x.org".to_owned()]);
        let many: Vec<String> = (0..=MAX_DOMAINS).map(|i| format!("d{i}.com")).collect();
        assert!(normalize_policy(NetworkPolicy { mode: NetworkAccessMode::All, domains: many }).is_err());
    }

    #[test]
    fn matching() {
        assert!(host_matches("github.com", "github.com"));
        assert!(!host_matches("github.com", "api.github.com"));
        assert!(!host_matches("github.com", "evilgithub.com"));
        assert!(host_matches("*.githubusercontent.com", "raw.githubusercontent.com"));
        assert!(!host_matches("*.githubusercontent.com", "githubusercontent.com"));
        assert!(!host_matches("*.githubusercontent.com", "xgithubusercontent.com"));
    }

    #[test]
    fn local_hosts() {
        for h in [
            "localhost",
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "169.254.169.254",
            "::1",
            "fd00::1",
            "router",
            "nas.local",
            "100.64.0.1",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_local_host(h), "{h}");
        }
        for h in ["github.com", "8.8.8.8", "2606:4700::1111"] {
            assert!(!is_local_host(h), "{h}");
        }
    }

    #[test]
    fn policy_table() {
        use NetworkAccessMode as M;
        use PermissionEffect as E;
        let gh = NetTarget::Url(Some("github.com".into()));
        let other = NetTarget::Url(Some("example.org".into()));
        let lan = NetTarget::Url(Some("192.168.1.10".into()));
        let off = evaluate(&pol(M::Off, &["github.com"]), &gh);
        assert_eq!((off.effect, off.code), (E::Deny, CODE_OFF));
        assert!(off.message.contains(SETTINGS_PATH) && off.message.contains("request_network_access"));
        let ask = pol(M::Ask, &["github.com"]);
        assert_eq!(evaluate(&ask, &gh).effect, E::Allow);
        assert_eq!((evaluate(&ask, &other).effect, evaluate(&ask, &other).code), (E::Ask, CODE_ASK));
        assert_eq!(evaluate(&ask, &NetTarget::Search).effect, E::Ask);
        assert_eq!(evaluate(&ask, &lan).code, CODE_PRIVATE);
        let list = pol(M::Allowlist, &["github.com", "*.githubusercontent.com"]);
        assert_eq!(evaluate(&list, &gh).effect, E::Allow);
        assert_eq!(evaluate(&list, &NetTarget::Url(Some("raw.githubusercontent.com".into()))).effect, E::Allow);
        let miss = evaluate(&list, &other);
        assert_eq!((miss.effect, miss.code), (E::Deny, CODE_NOT_ALLOWLISTED));
        assert!(miss.message.contains("example.org"), "{}", miss.message);
        assert_eq!(evaluate(&list, &NetTarget::Search).code, CODE_SEARCH_ALLOWLIST);
        assert_eq!(evaluate(&list, &lan).effect, E::Deny);
        assert_eq!(evaluate(&list, &NetTarget::Url(None)).code, CODE_INVALID_URL);
        let all = pol(M::All, &[]);
        assert_eq!(evaluate(&all, &other).effect, E::Allow);
        assert_eq!(evaluate(&all, &NetTarget::Search).effect, E::Allow);
        assert_eq!(evaluate(&all, &lan).effect, E::Ask);
        // MCP tools / shell network use are never auto-allowed.
        for m in [M::Ask, M::Allowlist, M::All] {
            assert_eq!(evaluate(&pol(m, &[]), &NetTarget::Command).effect, E::Ask, "{m:?}");
            assert_eq!(evaluate(&pol(m, &[]), &NetTarget::Tool).effect, E::Ask, "{m:?}");
        }
        assert_eq!(evaluate(&pol(M::Off, &[]), &NetTarget::Command).effect, E::Deny);
        assert_eq!(classify(&Resource::Other { value: format!("{WEB_SEARCH_PREFIX}go2rtc") }), NetTarget::Search);
        assert_eq!(classify(&Resource::Other { value: "mcp__x__y".into() }), NetTarget::Tool);
    }
}
