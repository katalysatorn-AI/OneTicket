use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("not found")]
    NotFound,
    #[error("not authenticated")]
    Unauthorized,
    #[error("forbidden")]
    Forbidden,
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Conflict(String),
    /// 429: e.g. too many failed sign-ins.
    #[error("{0}")]
    TooManyRequests(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        AppError::Internal(e.into())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = match &self {
            AppError::NotFound => StatusCode::NOT_FOUND,
            AppError::Unauthorized => StatusCode::UNAUTHORIZED,
            AppError::Forbidden => StatusCode::FORBIDDEN,
            AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
            AppError::Conflict(_) => StatusCode::CONFLICT,
            AppError::TooManyRequests(_) => StatusCode::TOO_MANY_REQUESTS,
            AppError::Internal(e) => {
                tracing::error!("internal error: {e:#}");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let msg = match &self {
            AppError::Internal(_) => "internal server error".to_string(),
            other => other.to_string(),
        };
        (status, Json(json!({ "error": msg }))).into_response()
    }
}

pub type AppResult<T> = Result<T, AppError>;

/// Every API error is JSON, `{"error": "..."}`. AppError already is; this
/// turns the rest into it: axum's own rejections (a body that isn't JSON or
/// doesn't fit, a bad query string, a wrong Content-Type: plain text) and an
/// unsupported method (405, empty). A body that doesn't fit the expected
/// JSON (axum's 422) is a 400 like every other invalid input.
pub async fn json_errors(res: axum::response::Response) -> axum::response::Response {
    use axum::{
        body::to_bytes,
        http::{header, StatusCode},
        response::IntoResponse,
    };
    let status = res.status();
    let is_json = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if !(status.is_client_error() || status.is_server_error()) || is_json {
        return res;
    }
    let (parts, body) = res.into_parts();
    let text = to_bytes(body, 16 * 1024).await.map(|b| String::from_utf8_lossy(&b).trim().to_string()).unwrap_or_default();
    let message = match status {
        StatusCode::METHOD_NOT_ALLOWED => "method not allowed".to_string(),
        _ if text.is_empty() => status.canonical_reason().unwrap_or("error").to_lowercase(),
        _ => text,
    };
    let status = if status == StatusCode::UNPROCESSABLE_ENTITY { StatusCode::BAD_REQUEST } else { status };
    let mut out = (status, axum::Json(serde_json::json!({ "error": message }))).into_response();
    // Keep headers such as Allow (405) and Retry-After (429).
    for (k, v) in parts.headers.iter() {
        if k != header::CONTENT_TYPE && k != header::CONTENT_LENGTH {
            out.headers_mut().insert(k.clone(), v.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, http::StatusCode, response::IntoResponse};

    async fn body(res: axum::response::Response) -> (StatusCode, String, String) {
        let ct = res.headers().get("content-type").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        let s = res.status();
        (s, ct, String::from_utf8(to_bytes(res.into_body(), 1 << 16).await.unwrap().to_vec()).unwrap())
    }

    #[tokio::test]
    async fn turns_plain_errors_into_json() {
        let (s, ct, b) = body(json_errors((StatusCode::UNPROCESSABLE_ENTITY, "title: invalid type").into_response()).await).await;
        assert_eq!((s, ct.as_str(), b.as_str()), (StatusCode::BAD_REQUEST, "application/json", r#"{"error":"title: invalid type"}"#));
        let res = (StatusCode::METHOD_NOT_ALLOWED, [("allow", "GET,HEAD")]).into_response();
        let res = json_errors(res).await;
        assert_eq!(res.headers()["allow"], "GET,HEAD");
        let (s, _, b) = body(res).await;
        assert_eq!((s, b.as_str()), (StatusCode::METHOD_NOT_ALLOWED, r#"{"error":"method not allowed"}"#));
        let (_, _, b) = body(json_errors(StatusCode::NOT_FOUND.into_response()).await).await;
        assert_eq!(b, r#"{"error":"not found"}"#);
    }

    #[tokio::test]
    async fn leaves_json_and_success_alone() {
        let (_, _, b) = body(json_errors(AppError::Conflict("taken".into()).into_response()).await).await;
        assert_eq!(b, r#"{"error":"taken"}"#);
        let (s, _, b) = body(json_errors("ok".into_response()).await).await;
        assert_eq!((s, b.as_str()), (StatusCode::OK, "ok"));
    }
}
