//! Shared API-key provider contract; canonical definitions live in
//! `xai_tool_types::api_key` so login can implement them without a reverse
//! dependency on the tool runtime.

pub use xai_tool_types::{ApiKeyProvider, SharedApiKeyProvider, SideCallBearerError};

/// Resolve the bearer for the next request from the provider.
pub(crate) async fn resolve_bearer(provider: Option<&SharedApiKeyProvider>) -> Option<String> {
    match provider {
        Some(p) => p.current_api_key_async().await,
        None => None,
    }
}
