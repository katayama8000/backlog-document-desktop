use serde::{Deserialize, Serialize};

/// One entry of Backlog's `{"errors": [...]}` error body.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiErrorItem {
    pub message: String,
    pub code: i64,
    #[serde(default)]
    pub more_info: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ApiErrorBody {
    pub errors: Vec<ApiErrorItem>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid Backlog space URL: {0}")]
    InvalidSpaceUrl(String),

    /// The request could not reach the server (DNS, connection, timeout, ...).
    #[error("network error: {0}")]
    Network(#[source] reqwest::Error),

    /// The server answered with a non-success status.
    #[error("Backlog API error (HTTP {status}): {}", summary(.errors))]
    Api {
        status: u16,
        errors: Vec<ApiErrorItem>,
    },

    /// The response body could not be decoded.
    #[error("unexpected response: {0}")]
    Decode(#[source] reqwest::Error),
}

impl Error {
    /// Wraps a failed request. The URL is dropped from the error: with an
    /// API key it carries `?apiKey=…`, and error messages reach the UI.
    pub(crate) fn network(e: reqwest::Error) -> Self {
        Error::Network(e.without_url())
    }

    /// Wraps an undecodable response, dropping the URL like [`Error::network`].
    pub(crate) fn decode(e: reqwest::Error) -> Self {
        Error::Decode(e.without_url())
    }

    /// True when the server could not be reached, so cached data should be used.
    pub fn is_offline(&self) -> bool {
        matches!(self, Error::Network(_))
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            Error::Api { status, .. } => Some(*status),
            _ => None,
        }
    }
}

/// A real [`Error::Network`], for tests: a request to a loopback port that refuses it.
#[cfg(any(test, feature = "test-util"))]
pub async fn refused_connection() -> Error {
    let e = reqwest::Client::new()
        .get("http://127.0.0.1:1/")
        .send()
        .await
        .expect_err("port 1 refuses connections");
    Error::network(e)
}

fn summary(errors: &[ApiErrorItem]) -> String {
    match errors.first() {
        Some(e) => e.message.clone(),
        None => "no error details".to_string(),
    }
}

#[cfg(test)]
mod url_tests {
    use super::*;

    #[test]
    fn network_errors_do_not_show_the_request_url() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // Port 1 on loopback refuses the connection without leaving the machine.
        let e = runtime
            .block_on(
                reqwest::Client::new()
                    .get("http://127.0.0.1:1/api/v2/users/myself?apiKey=secret-key")
                    .send(),
            )
            .unwrap_err();
        assert!(e.to_string().contains("secret-key"), "precondition: {e}");

        let message = Error::network(e).to_string();
        assert!(!message.contains("secret-key"), "{message}");
        assert!(!message.contains("apiKey"), "{message}");
    }
}
