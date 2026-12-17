use reqwest::header::{ACCEPT, AUTHORIZATION};
use reqwest::{Client, Method, StatusCode};
use std::time::Duration;
use thiserror::Error;
use url::Url;

/// Maximum response body size accepted from monitored services (2 MiB).
pub const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

/// Errors returned when fetching from monitored HTTP endpoints.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FetchError {
    #[error("invalid URL")]
    InvalidUrl,
    #[error("unauthorized")]
    Unauthorized,
    #[error("redirected")]
    Redirected,
    #[error("http-{0}")]
    HttpStatus(u16),
    #[error("too-large")]
    TooLarge,
    #[error("unreachable")]
    Unreachable,
}

impl FetchError {
    /// Machine-readable error code matching the Hindsight Monitor state machine.
    pub fn code(&self) -> String {
        match self {
            FetchError::InvalidUrl => "unreachable".to_string(),
            FetchError::Unauthorized => "unauthorized".to_string(),
            FetchError::Redirected => "redirected".to_string(),
            FetchError::HttpStatus(code) => format!("http-{code}"),
            FetchError::TooLarge => "too-large".to_string(),
            FetchError::Unreachable => "unreachable".to_string(),
        }
    }
}

/// Normalize and validate an `http://` or `https://` base URL, stripping trailing slashes.
/// Returns an empty string if invalid, overly long, or carrying credentials/query/fragment.
pub fn normalize_base_url(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.is_empty() || s.len() > 200 {
        return String::new();
    }
    while s.ends_with('/') {
        s.pop();
    }
    let Ok(parsed) = Url::parse(&s) else {
        return String::new();
    };
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return String::new();
    }
    if parsed.host_str().map(str::is_empty).unwrap_or(true) {
        return String::new();
    }
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return String::new();
    }
    s
}

/// Strict canonical loopback check: accepts `localhost`, `::1` / `[::1]`,
/// or canonical decimal `127.0.0.0/8` IPv4 addresses (rejects leading zeros and DNS lookalikes).
pub fn is_canonical_loopback_host(host: &str) -> bool {
    let mut h = host.trim().to_ascii_lowercase();
    while h.ends_with('.') {
        h.pop();
    }
    if h == "localhost" || h == "::1" || h == "[::1]" {
        return true;
    }
    let parts: Vec<&str> = h.split('.').collect();
    if parts.len() != 4 || parts[0] != "127" {
        return false;
    }
    for part in parts {
        let Ok(num) = part.parse::<u8>() else {
            return false;
        };
        if num.to_string() != part {
            return false;
        }
    }
    true
}

/// Return true if Bearer tokens may be transmitted to `url_str` (`https://` or canonical loopback).
pub fn token_allowed_for_url(url_str: &str) -> bool {
    let Ok(parsed) = Url::parse(url_str) else {
        return false;
    };
    if parsed.scheme() == "https" {
        return true;
    }
    if parsed.scheme() == "http" {
        return parsed
            .host_str()
            .map(is_canonical_loopback_host)
            .unwrap_or(false);
    }
    false
}

/// Return true if `raw` is a syntactically valid `http://` or `https://` URL safe for OS opener.
pub fn is_safe_external_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw.trim()) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().map(|h| !h.is_empty()).unwrap_or(false)
}

/// Percent-encode a URL path segment using RFC 3986 unreserved characters (`A-Za-z0-9-._~`).
pub fn encode_path_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for &b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// Clean an API token from file or environment: first non-empty line, trimmed,
/// strips optional `Bearer ` prefix, printable ASCII (`0x21..=0x7E`), max 4096 chars.
pub fn clean_token(raw: &str) -> String {
    let first_line = raw.lines().next().unwrap_or("");
    let mut s = first_line.trim();
    if s.len() >= 7 && s[..7].eq_ignore_ascii_case("bearer ") {
        s = s[7..].trim();
    }
    if s.is_empty() || s.len() > 4096 {
        return String::new();
    }
    if !s.bytes().all(|b| (0x21..=0x7E).contains(&b)) {
        return String::new();
    }
    s.to_string()
}

fn effective_port(url: &Url) -> Option<u16> {
    url.port_or_known_default()
}

/// Build an HTTP client that blocks off-origin redirects (preserving Authorization secrecy).
pub fn build_safe_http_client() -> Result<Client, reqwest::Error> {
    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.stop();
        }
        if let Some(orig) = attempt.previous().first() {
            let next = attempt.url();
            let same_scheme = orig.scheme().eq_ignore_ascii_case(next.scheme());
            let same_host = orig
                .host_str()
                .zip(next.host_str())
                .map(|(a, b)| a.eq_ignore_ascii_case(b))
                .unwrap_or(false);
            let same_port = effective_port(orig) == effective_port(next);
            if same_scheme && same_host && same_port {
                return attempt.follow();
            }
        }
        attempt.stop()
    });

    Client::builder()
        .timeout(Duration::from_secs(10))
        .connect_timeout(Duration::from_secs(5))
        .redirect(redirect_policy)
        .user_agent("traylet/0.1")
        .build()
}

/// Execute an HTTP request with optional Bearer token, same-origin redirect rejection,
/// and a strict `MAX_RESPONSE_BYTES` (2 MiB) body cap.
pub async fn fetch_bounded_bytes(
    client: &Client,
    method: Method,
    url: &str,
    bearer_token: Option<&str>,
    accept: &str,
    json_body: Option<serde_json::Value>,
) -> Result<Vec<u8>, FetchError> {
    if Url::parse(url).is_err() {
        return Err(FetchError::InvalidUrl);
    }

    let mut req = client.request(method, url).header(ACCEPT, accept);
    if let Some(token) = bearer_token {
        if !token.is_empty() && token_allowed_for_url(url) {
            req = req.header(AUTHORIZATION, format!("Bearer {token}"));
        }
    }
    if let Some(body) = json_body {
        req = req.json(&body);
    }

    let mut resp = req.send().await.map_err(|_| FetchError::Unreachable)?;
    let status = resp.status();

    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return Err(FetchError::Unauthorized);
    }
    if status.is_redirection() {
        return Err(FetchError::Redirected);
    }
    if !status.is_success() {
        return Err(FetchError::HttpStatus(status.as_u16()));
    }

    if let Some(len) = resp.content_length() {
        if len as usize > MAX_RESPONSE_BYTES {
            return Err(FetchError::TooLarge);
        }
    }

    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| FetchError::Unreachable)? {
        if buf.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err(FetchError::TooLarge);
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}
