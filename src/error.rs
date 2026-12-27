use serde_json::Value;
use thiserror::Error;

/// Structured errors returned by the Fogless SDK.
/// API keys are never included in formatted error messages.
#[derive(Debug, Error)]
pub enum FoglessError {
    #[error("fogless auth error (status {status:?}, code {code:?}): {message}")]
    Auth {
        message: String,
        status: Option<u16>,
        code: Option<i64>,
    },

    #[error("fogless tier upgrade required (tier {required_tier:?}, code {code:?}): {message}")]
    Tier {
        message: String,
        status: Option<u16>,
        code: Option<i64>,
        required_tier: Option<String>,
    },

    #[error("fogless rate limited (retry_after={retry_after_sec:?}s): {message}")]
    RateLimit {
        message: String,
        status: Option<u16>,
        code: Option<i64>,
        retry_after_sec: Option<u64>,
        retry_after_jitter_sec: Option<u64>,
    },

    #[error("fogless method not supported (code {code}): {message}")]
    MethodNotSupported {
        message: String,
        code: i64,
        hint: Option<String>,
        not_validator_rpc: bool,
    },

    #[error("fogless timeout (status {status:?}): {message}")]
    Timeout {
        message: String,
        status: Option<u16>,
        code: Option<i64>,
    },

    #[error("fogless rpc error (code {code:?}, status {status:?}): {message}")]
    Rpc {
        message: String,
        status: Option<u16>,
        code: Option<i64>,
        data: Option<Value>,
    },

    #[error("fogless http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("fogless serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

pub fn map_rpc_error(
    code: i64,
    message: String,
    status: Option<u16>,
    data: Option<Value>,
    retry_after_sec: Option<u64>,
    retry_after_jitter_sec: Option<u64>,
) -> FoglessError {
    if code == -32001 || status == Some(401) {
        return FoglessError::Auth {
            message,
            status: status.or(Some(401)),
            code: Some(code),
        };
    }
    if code == -32004 || status == Some(403) {
        let required_tier = data
            .as_ref()
            .and_then(|d| d.get("requiredTier"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        return FoglessError::Tier {
            message,
            status: status.or(Some(403)),
            code: Some(code),
            required_tier,
        };
    }
    if code == -32029 || status == Some(429) {
        return FoglessError::RateLimit {
            message,
            status: status.or(Some(429)),
            code: Some(code),
            retry_after_sec,
            retry_after_jitter_sec,
        };
    }
    if code == -32601 {
        let hint = data
            .as_ref()
            .and_then(|d| d.get("hint"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let not_validator_rpc = data
            .as_ref()
            .and_then(|d| d.get("notValidatorRpc"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        return FoglessError::MethodNotSupported {
            message,
            code,
            hint,
            not_validator_rpc,
        };
    }
    if code == -32054 || status == Some(504) {
        return FoglessError::Timeout {
            message,
            status: status.or(Some(504)),
            code: Some(code),
        };
    }
    FoglessError::Rpc {
        message,
        status,
        code: Some(code),
        data,
    }
}
