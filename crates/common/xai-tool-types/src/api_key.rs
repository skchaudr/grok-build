//! Minimal key-provider interface shared by authentication and tool HTTP clients.
//! The trait lives outside the concrete tool implementation crate to avoid a
//! backwards Login → Tools dependency.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Why an outbound call to an xAI service has no xAI credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideCallBearerError {
    ForeignSession,
    Missing,
}

impl fmt::Display for SideCallBearerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ForeignSession => "this account's login is not an xAI credential; image, video, and voice need an xAI API key or an xAI login",
            Self::Missing => "no xAI credential available; run `grok login` or set XAI_API_KEY",
        })
    }
}

impl std::error::Error for SideCallBearerError {}

/// Resolves the current API key for outbound tool HTTP requests.
pub trait ApiKeyProvider: Send + Sync + 'static {
    /// Synchronous cached read without refresh.
    fn current_api_key(&self) -> Option<String>;

    /// Per-request resolve; auth providers can override to refresh credentials.
    fn current_api_key_async(&self) -> Pin<Box<dyn Future<Output = Option<String>> + Send + '_>> {
        Box::pin(std::future::ready(self.current_api_key()))
    }

    /// A provider must classify its credential before allowing a direct call to xAI.
    fn side_call_bearer(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<String, SideCallBearerError>> + Send + '_>> {
        Box::pin(std::future::ready(Err(SideCallBearerError::Missing)))
    }
}

pub type SharedApiKeyProvider = Arc<dyn ApiKeyProvider>;
