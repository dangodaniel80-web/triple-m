use std::time::Duration;

use thiserror::Error;

use crate::capability::CapabilityError;

/// Every error the core library can return.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("capability id '{0}' is not valid: use lowercase letters, digits and single dashes")]
    InvalidId(String),

    #[error("a capability with id '{0}' is already registered")]
    DuplicateId(String),

    #[error("capability '{id}' did not finish within {limit:?}")]
    Timeout { id: String, limit: Duration },

    #[error("capability '{id}' failed")]
    Capability {
        id: String,
        #[source]
        source: CapabilityError,
    },

    #[error("problem backlog is invalid: {0}")]
    InvalidBacklog(String),

    #[error("problem backlog is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
}
