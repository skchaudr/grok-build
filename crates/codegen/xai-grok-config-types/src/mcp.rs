//! This module re-exports the MCP server config types from `xai-grok-config`.
//! It also holds `RelaySyncConfig`.

use agent_client_protocol as acp;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub use xai_grok_config::{
    KNOWN_MCP_SERVER_FIELDS, McpConfig, McpJsonOAuthBlock, McpPreferenceSource, McpPreferencesFile,
    McpServerConfig, McpServerConfigProblem, McpServerPreferences, McpServerProblemSeverity,
    McpServerTransportConfig, McpSetupConfig, McpSetupDerivedValue, McpSetupField,
    McpSetupFieldType, McpSetupOption, McpSetupResolution,
};

/// Configuration for relay session sharing, set in config.toml under the `[relay]` section.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RelaySyncConfig {
    pub enabled: Option<bool>,
}

impl RelaySyncConfig {
    /// Check if relay sync is enabled. `GROK_RELAY_SYNC_ENABLED` takes precedence over config.
    pub fn is_enabled(&self) -> bool {
        if let Ok(env_val) = std::env::var("GROK_RELAY_SYNC_ENABLED") {
            return env_val.eq_ignore_ascii_case("true") || env_val == "1";
        }
        self.enabled.unwrap_or(false)
    }
}

/// ACP SDK server registration is a wire DTO, not an MCP transport client.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct AcpServerEntry {
    pub name: String,
    #[serde(rename = "serverId")]
    pub server_id: String,
}

#[cfg(test)]
mod acp_sdk_registration_tests {
    use super::AcpServerEntry;

    #[test]
    fn server_id_uses_the_original_acp_wire_name() {
        let decoded: AcpServerEntry =
            serde_json::from_value(serde_json::json!({"name": "local", "serverId": "sdk-1"}))
                .unwrap();
        assert_eq!(decoded.name, "local");
        assert_eq!(decoded.server_id, "sdk-1");
        assert!(
            serde_json::from_value::<AcpServerEntry>(
                serde_json::json!({"name": "local", "server_id": "sdk-1"})
            )
            .is_err()
        );
    }
}

/// Keep the last MCP server definition for each name, retaining list order.
/// Configuration parsing must not import the stock MCP transport runtime.
pub fn dedupe_mcp_servers_last_wins(servers: &mut Vec<acp::McpServer>) {
    let mut seen = std::collections::HashSet::new();
    let mut dropped = 0usize;
    for index in (0..servers.len()).rev() {
        let name = mcp_server_name(&servers[index]).to_owned();
        if !seen.insert(name) {
            servers.remove(index);
            dropped += 1;
        }
    }
    if dropped > 0 {
        tracing::warn!(
            dropped,
            "MCP config has duplicate server names; keeping the last definition of each"
        );
    }
}

/// Bound configured MCP servers before any resource-heavy client discovery.
pub fn cap_mcp_servers(servers: &mut Vec<acp::McpServer>, limit: usize) {
    if servers.len() > limit {
        tracing::warn!(
            configured = servers.len(),
            cap = limit,
            "MCP config exceeds the server cap; keeping the first entries in config order"
        );
        servers.truncate(limit);
    }
}

/// Per-MCP-server config overrides from `_meta.mcpConfig` in session/new or session/load.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerMetaConfig {
    /// Init handshake timeout in ms. Overrides config.toml `startup_timeout_sec`.
    #[serde(default)]
    pub startup_timeout_ms: Option<u64>,
    /// Per-tool-call timeout in ms. Overrides config.toml `tool_timeout_sec`.
    #[serde(default)]
    pub tool_timeout_ms: Option<u64>,
    /// Per-tool timeout overrides in ms: `{ "create_issue": 120000, "search": 30000 }`.
    /// Overrides config.toml `tool_timeouts` (and `tool_timeout_sec`) for matching tools.
    #[serde(default)]
    pub tool_timeouts_ms: Option<HashMap<String, u64>>,
    /// Also keep the raw base64 in tool-result text, in addition to the vision-token rendering.
    /// The agent can then decode and forward it via path-based tools like `send_file`.
    /// Costs ~2× tokens per image. Default `false`. See `format_mcp_image`.
    #[serde(default)]
    pub expose_image_base64: Option<bool>,
}

/// Maps MCP server name to its per-server config overrides from `_meta.mcpConfig`.
pub type McpMetaConfigMap = HashMap<String, McpServerMetaConfig>;

/// Parse `mcpConfig` from a session request's `_meta`. Empty map if absent/invalid.
pub fn parse_mcp_meta_config(
    meta: Option<&serde_json::Map<String, serde_json::Value>>,
) -> McpMetaConfigMap {
    meta.and_then(|m| m.get("mcpConfig"))
        .and_then(|v| serde_json::from_value::<McpMetaConfigMap>(v.clone()).ok())
        .unwrap_or_default()
}

/// Extract the name from an MCP server enum variant.
pub fn mcp_server_name(server: &acp::McpServer) -> &str {
    match server {
        acp::McpServer::Stdio(stdio) => &stdio.name,
        acp::McpServer::Http(http) => &http.name,
        acp::McpServer::Sse(sse) => &sse.name,
        // TODO(acp-0.10): `McpServer` is #[non_exhaustive].
        _ => "unknown",
    }
}

#[cfg(test)]
mod mcp_list_policy_tests {
    use super::*;

    #[test]
    fn shared_dedupe_keeps_last_definition_in_its_original_position() {
        let server = |name: &str, url: &str| {
            acp::McpServer::Http(acp::McpServerHttp::new(name, url).headers(vec![]))
        };
        let mut configs = vec![
            server("dup", "http://old.invalid/mcp"),
            server("other", "http://other.invalid/mcp"),
            server("dup", "http://new.invalid/mcp"),
        ];
        dedupe_mcp_servers_last_wins(&mut configs);
        assert_eq!(configs.len(), 2);
        assert_eq!(mcp_server_name(&configs[0]), "other");
        assert_eq!(mcp_server_name(&configs[1]), "dup");
        assert_eq!(
            serde_json::to_value(&configs[1]).unwrap(),
            serde_json::to_value(server("dup", "http://new.invalid/mcp")).unwrap(),
        );
    }

    #[test]
    fn shared_cap_keeps_first_entries() {
        let server = |name: &str| {
            acp::McpServer::Http(
                acp::McpServerHttp::new(name, "http://server.invalid/mcp").headers(vec![]),
            )
        };
        let mut configs = vec![server("first"), server("second"), server("third")];
        cap_mcp_servers(&mut configs, 2);
        assert_eq!(
            configs.iter().map(mcp_server_name).collect::<Vec<_>>(),
            ["first", "second"],
        );
    }
}
