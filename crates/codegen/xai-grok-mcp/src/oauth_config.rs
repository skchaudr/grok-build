//! The host's TOML parsing (`McpServerConfig::oauth_config`) builds these types; [`crate::oauth`] consumes them.
//! Historical MCP SDK import path: the canonical values live in `xai-grok-config`, the crate that
//! parses them out of the config layers, so a map built there flows through without conversion.

pub use xai_grok_config::{McpOAuthConfig, McpOAuthConfigMap};
