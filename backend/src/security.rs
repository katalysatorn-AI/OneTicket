//! Security headers on every response, and keeping secrets out of logs.

use axum::{
    extract::Request,
    http::{header, HeaderValue},
    middleware::Next,
    response::Response,
};

/// What the app's pages may load: only its own scripts, styles, images and
/// API. Inline styles are allowed (Vue and the editor set them); inline
/// scripts are not. Responses that set their own policy (images, the logo)
/// keep it.
pub const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
    img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; object-src 'none'; \
    base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

pub async fn headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    let defaults = [
        (header::CONTENT_SECURITY_POLICY, CSP),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "same-origin"),
    ];
    for (name, value) in defaults {
        if !h.contains_key(&name) {
            h.insert(name, HeaderValue::from_static(value));
        }
    }
    res
}

/// A request path as it may be logged: webhook URLs carry their secret
/// token, which is replaced.
pub fn loggable_path(path: &str) -> String {
    match path.strip_prefix("/api/webhooks/") {
        Some(rest) if !rest.is_empty() => "/api/webhooks/[token]".into(),
        _ => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webhook_tokens_are_not_logged() {
        assert_eq!(loggable_path("/api/webhooks/0123abcd"), "/api/webhooks/[token]");
        assert_eq!(loggable_path("/api/webhooks/"), "/api/webhooks/");
        assert_eq!(loggable_path("/api/tickets/TICK00001"), "/api/tickets/TICK00001");
    }
}
