use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

/// Erro padrão das rotas HTTP.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("não encontrado")]
    NotFound,
    #[error("{0}")]
    BadRequest(String),
    #[error("não autorizado")]
    Unauthorized,
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    TooMany(String),
    /// A operação foi entendida e falhou: a mensagem é para a pessoa.
    #[error("{0}")]
    Failed(String),
    #[error("erro interno. Veja os logs do RustBerth")]
    Internal(anyhow::Error),
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        if e.downcast_ref::<crate::deploy::Busy>().is_some() {
            return ApiError::Conflict(e.to_string());
        }
        match e.downcast::<sqlx::Error>() {
            Ok(e) => e.into(),
            Err(e) => ApiError::Failed(format!("{e:#}")),
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::RowNotFound => ApiError::NotFound,
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                ApiError::Conflict(format!("valor duplicado: {}", db.message()))
            }
            other => ApiError::Internal(other.into()),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self {
            ApiError::NotFound => StatusCode::NOT_FOUND,
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::Unauthorized => StatusCode::UNAUTHORIZED,
            ApiError::Conflict(_) => StatusCode::CONFLICT,
            ApiError::Forbidden(_) => StatusCode::FORBIDDEN,
            ApiError::TooMany(_) => StatusCode::TOO_MANY_REQUESTS,
            ApiError::Failed(m) => {
                tracing::warn!(error = %m, "operação falhou");
                StatusCode::UNPROCESSABLE_ENTITY
            }
            ApiError::Internal(e) => {
                tracing::error!(error = ?e, "erro interno");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        (status, Json(json!({ "error": self.to_string() }))).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
