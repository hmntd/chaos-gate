use axum::body::Body;
use axum::http::{Response, StatusCode, Uri, header};
use axum::response::IntoResponse;
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "ui/dist"]
struct UiAssets;

pub async fn serve_ui(uri: Uri) -> impl IntoResponse {
    let path = uri
        .path()
        .strip_prefix("/_chaos/")
        .or_else(|| uri.path().strip_prefix("/_chaos"))
        .unwrap_or("")
        .trim_start_matches('/');

    let target = if path.is_empty() { "index.html" } else { path };

    let resolved = UiAssets::get(target)
        .map(|file| (file, mime_for_path(target)))
        .or_else(|| UiAssets::get("index.html").map(|file| (file, "text/html; charset=utf-8")));

    match resolved {
        Some((file, mime)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .body(Body::from(file.data.into_owned()))
            .unwrap(),
        None => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::from("UI asset not found"))
            .unwrap(),
    }
}

fn mime_for_path(path: &str) -> &'static str {
    if path.ends_with(".html") || !path.contains('.') {
        "text/html; charset=utf-8"
    } else if path.ends_with(".js") {
        "application/javascript; charset=utf-8"
    } else if path.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if path.ends_with(".svg") {
        "image/svg+xml"
    } else if path.ends_with(".png") {
        "image/png"
    } else if path.ends_with(".json") {
        "application/json"
    } else {
        "application/octet-stream"
    }
}
