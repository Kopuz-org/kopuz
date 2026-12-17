use api::{ApiError, ErrorCode};

pub(crate) fn db_error(error: db::DbError) -> ApiError {
    ApiError::internal(format!("database error: {error}"))
}

pub(crate) fn source_error(error: server::source::SourceError) -> ApiError {
    use server::source::SourceError;
    match error {
        SourceError::Unsupported(what) => ApiError::unsupported(what),
        SourceError::InvalidInput(message) => ApiError::invalid_input(message),
        SourceError::Backend(message) => ApiError::internal(message),
        SourceError::Auth | SourceError::Connectivity => {
            ApiError::new(source_error_code(&error), error.to_string())
        }
        SourceError::Refused(_, ref message) => {
            ApiError::new(source_error_code(&error), message.clone())
        }
    }
}

/// The wire code for a source failure, for paths that carry only a code and
/// a message, such as a failed track load.
pub(crate) fn source_error_code(error: &server::source::SourceError) -> ErrorCode {
    use server::source::{Refusal, SourceError};
    match error {
        SourceError::Unsupported(_) => ErrorCode::Unsupported,
        SourceError::InvalidInput(_) => ErrorCode::InvalidInput,
        SourceError::Backend(_) => ErrorCode::Internal,
        SourceError::Auth | SourceError::Refused(Refusal::SessionExpired, _) => {
            ErrorCode::SourceAuthExpired
        }
        SourceError::Connectivity | SourceError::Refused(Refusal::Network, _) => {
            ErrorCode::SourceUnreachable
        }
        SourceError::Refused(Refusal::Challenged, _) => ErrorCode::SourceChallenged,
        SourceError::Refused(Refusal::ServiceRefused, _) => ErrorCode::SourceRefused,
        SourceError::Refused(Refusal::Unavailable, _) => ErrorCode::ItemUnavailable,
    }
}
