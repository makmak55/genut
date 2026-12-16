use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    BadRequest(String),
    /// 400 mit strukturiertem `detail` (z. B. `{"fehler": [...]}`).
    #[error("{0}")]
    BadRequestJson(Value),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Internal(String),
}

impl AppError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::BadRequest(message.into())
    }

    pub fn bad_request_json(wert: Value) -> Self {
        Self::BadRequestJson(wert)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::Forbidden(message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(message.into())
    }

    fn status(&self) -> StatusCode {
        match self {
            Self::BadRequest(_) | Self::BadRequestJson(_) => StatusCode::BAD_REQUEST,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();
        if let Self::BadRequestJson(detail) = self {
            return (status, Json(json!({ "detail": detail }))).into_response();
        }
        let message = self.to_string();
        (status, Json(json!({ "detail": message }))).into_response()
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(error: serde_json::Error) -> Self {
        Self::BadRequest(error.to_string())
    }
}

impl From<anyhow::Error> for AppError {
    fn from(error: anyhow::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<crate::projekt::ProjektFehler> for AppError {
    fn from(error: crate::projekt::ProjektFehler) -> Self {
        match error {
            crate::projekt::ProjektFehler::NichtGefunden(slug) => {
                Self::NotFound(format!("Projekt {slug} nicht gefunden"))
            }
            anderer => Self::Internal(anderer.to_string()),
        }
    }
}

impl From<crate::pipeline::PipelineFehler> for AppError {
    fn from(error: crate::pipeline::PipelineFehler) -> Self {
        match error {
            crate::pipeline::PipelineFehler::Abbruch => {
                Self::Conflict("Auftrag abgebrochen".into())
            }
            crate::pipeline::PipelineFehler::Wert(text) => Self::BadRequest(text),
            crate::pipeline::PipelineFehler::Modell(m) => Self::Internal(m.to_string()),
            crate::pipeline::PipelineFehler::Projekt(p) => p.into(),
            crate::pipeline::PipelineFehler::Io(e) => Self::Internal(e.to_string()),
            crate::pipeline::PipelineFehler::Json(e) => Self::BadRequest(e.to_string()),
            crate::pipeline::PipelineFehler::Intern(e) => Self::Internal(e.to_string()),
        }
    }
}

impl From<crate::gruppen::GruppenFehler> for AppError {
    fn from(error: crate::gruppen::GruppenFehler) -> Self {
        use crate::gruppen::GruppenFehler;
        match error {
            GruppenFehler::NameFehler(text) => Self::BadRequest(text),
            GruppenFehler::NameVergeben(_) => {
                Self::Conflict("Eine Gruppe mit diesem Namen gibt es schon.".into())
            }
            GruppenFehler::GruppeUnbekannt => Self::NotFound("Gruppe nicht gefunden".into()),
            GruppenFehler::Projekt(p) => p.into(),
            GruppenFehler::Io(e) => Self::Internal(e.to_string()),
            GruppenFehler::Json(e) => Self::Internal(e.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, AppError>;
