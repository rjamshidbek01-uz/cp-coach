use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum CoachError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("network error: {0}")]
    Http(String),
    #[error("source '{source_name}' unavailable: {message}")]
    SourceUnavailable { source_name: String, message: String },
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("configuration required: {0}")]
    NeedsConfig(String),
    #[error("AI service error: {0}")]
    Ai(String),
    #[error("{0}")]
    Other(String),
}

impl From<serde_json::Error> for CoachError {
    fn from(e: serde_json::Error) -> Self {
        CoachError::Invalid(format!("json: {e}"))
    }
}
impl From<reqwest::Error> for CoachError {
    fn from(e: reqwest::Error) -> Self {
        CoachError::Http(e.to_string())
    }
}
impl From<std::io::Error> for CoachError {
    fn from(e: std::io::Error) -> Self {
        CoachError::Other(format!("io: {e}"))
    }
}
impl From<csv::Error> for CoachError {
    fn from(e: csv::Error) -> Self {
        CoachError::Invalid(format!("csv: {e}"))
    }
}
impl From<anyhow::Error> for CoachError {
    fn from(e: anyhow::Error) -> Self {
        CoachError::Other(e.to_string())
    }
}

impl CoachError {
    pub fn kind(&self) -> &'static str {
        match self {
            CoachError::Db(_) => "db",
            CoachError::Http(_) => "network",
            CoachError::SourceUnavailable { .. } => "source_unavailable",
            CoachError::NotFound(_) => "not_found",
            CoachError::Invalid(_) => "invalid",
            CoachError::NeedsConfig(_) => "needs_config",
            CoachError::Ai(_) => "ai",
            CoachError::Other(_) => "other",
        }
    }
}

#[derive(Serialize)]
pub struct ErrorPayload {
    pub kind: String,
    pub message: String,
}

impl From<&CoachError> for ErrorPayload {
    fn from(e: &CoachError) -> Self {
        ErrorPayload { kind: e.kind().to_string(), message: e.to_string() }
    }
}

pub type Result<T> = std::result::Result<T, CoachError>;

pub fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(CoachError::Invalid(msg.into()))
}
