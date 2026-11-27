use axum::http::{HeaderMap, HeaderName, StatusCode, Uri, header};

static HOP_BY_HOP_HEADERS: [HeaderName; 9] = [
    header::CONNECTION,
    HeaderName::from_static("keep-alive"),
    header::PROXY_AUTHENTICATE,
    header::PROXY_AUTHORIZATION,
    header::TE,
    header::TRAILER,
    HeaderName::from_static("trailers"),
    header::TRANSFER_ENCODING,
    header::UPGRADE,
];

/// Removes RFC 7230 hop-by-hop headers and any extra headers nominated in `Connection`.
pub fn strip_hop_by_hop_headers(headers: &mut HeaderMap) {
    if headers.contains_key(header::CONNECTION) {
        let mut extra_headers: Vec<HeaderName> = Vec::new();
        for value in headers.get_all(header::CONNECTION) {
            if let Ok(s) = value.to_str() {
                for part in s.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty()
                        && let Ok(name) = HeaderName::from_bytes(trimmed.as_bytes())
                    {
                        extra_headers.push(name);
                    }
                }
            }
        }
        for name in extra_headers {
            headers.remove(&name);
        }
    }

    for name in &HOP_BY_HOP_HEADERS {
        headers.remove(name);
    }
}

pub fn build_upstream_uri(upstream_base: &str, original_uri: &Uri) -> Result<Uri, StatusCode> {
    let base = upstream_base.trim_end_matches('/');
    let path_and_query = original_uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");

    let mut target = String::with_capacity(base.len() + path_and_query.len());
    target.push_str(base);
    target.push_str(path_and_query);
    target.parse::<Uri>().map_err(|_| StatusCode::BAD_GATEWAY)
}

pub fn extract_client_ip(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
