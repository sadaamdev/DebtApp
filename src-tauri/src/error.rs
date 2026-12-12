use serde::ser::{Serialize, SerializeStruct, Serializer};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Unauthorized(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{message}")]
    RateLimited {
        message: String,
        retry_after_seconds: u64,
    },
    #[error("{0}")]
    Internal(String),
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Validation(_) => "validation",
            Self::Unauthorized(_) => "unauthorized",
            Self::NotFound(_) => "not_found",
            Self::Conflict(_) => "conflict",
            Self::RateLimited { .. } => "rate_limited",
            Self::Internal(_) => "internal",
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Validation(message)
            | Self::Unauthorized(message)
            | Self::NotFound(message)
            | Self::Conflict(message)
            | Self::Internal(message) => message,
            Self::RateLimited { message, .. } => message,
        }
    }
}

impl From<sqlx::Error> for AppError {
    fn from(error: sqlx::Error) -> Self {
        tracing::error!(error = %error, "database error");
        Self::Internal("An internal error occurred.".to_string())
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::RateLimited {
                retry_after_seconds,
                ..
            } => {
                let mut state = serializer.serialize_struct("AppError", 3)?;
                state.serialize_field("code", self.code())?;
                state.serialize_field("message", self.message())?;
                state.serialize_field(
                    "details",
                    &serde_json::json!({ "retryAfterSeconds": retry_after_seconds }),
                )?;
                state.end()
            }
            _ => {
                let mut state = serializer.serialize_struct("AppError", 2)?;
                state.serialize_field("code", self.code())?;
                state.serialize_field("message", self.message())?;
                state.end()
            }
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::AppError;
    use serde_json::json;

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(AppError::Validation(String::new()).code(), "validation");
        assert_eq!(AppError::Unauthorized(String::new()).code(), "unauthorized");
        assert_eq!(AppError::NotFound(String::new()).code(), "not_found");
        assert_eq!(AppError::Conflict(String::new()).code(), "conflict");
        assert_eq!(
            AppError::RateLimited {
                message: String::new(),
                retry_after_seconds: 1,
            }
            .code(),
            "rate_limited"
        );
        assert_eq!(AppError::Internal(String::new()).code(), "internal");
    }

    #[test]
    fn standard_errors_serialize_code_and_message() {
        let error = AppError::Validation("Enter a password.".to_string());
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({ "code": "validation", "message": "Enter a password." })
        );
    }

    #[test]
    fn rate_limited_errors_serialize_details() {
        let error = AppError::RateLimited {
            message: "Too many failed attempts.".to_string(),
            retry_after_seconds: 30,
        };
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({
                "code": "rate_limited",
                "message": "Too many failed attempts.",
                "details": { "retryAfterSeconds": 30 }
            })
        );
    }
}
