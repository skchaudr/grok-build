//! Model state — tracks available models and current selection.

use agent_client_protocol as acp;
use indexmap::IndexMap;
use xai_grok_shell::sampling::types::{
    CONTEXT_WINDOW_META_KEY, ModelNotice, REASONING_EFFORT_META_KEY, ReasoningEffort,
    ReasoningEffortOption, context_window_meta_value, parse_canonical_effort_token,
    parse_context_window_meta, parse_context_windows_meta, parse_model_notice_meta,
    parse_reasoning_effort_meta, parse_reasoning_efforts_meta, reasoning_effort_meta_value,
    supports_reasoning_effort_meta,
};

use crate::slash::commands::effort_levels::legacy_effort_options;

fn canonical_effort_if_offered(
    options: &[ReasoningEffortOption],
    token: &str,
) -> Option<ReasoningEffort> {
    parse_canonical_effort_token(token)
        .filter(|value| options.iter().any(|opt| opt.value == *value))
}

/// Why an effort token could not be applied to a model.
/// Shared by `/effort`, the CLI deferred switch, and headless so they classify the same input identically and differ only in how they report the error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EffortTokenError {
    /// The target model does not advertise `supportsReasoningEffort`.
    Unsupported,
    /// The token is neither a menu id nor a canonical value offered by this
    /// model's menu. `offered` is the model-specific list of option ids the
    /// user can type (never a hardcoded global set — so we do not advertise
    /// `none`/`minimal` when the model does not offer them).
    UnknownToken { token: String, offered: Vec<String> },
    /// No active model to resolve the effort against.
    NoActiveModel,
}

impl EffortTokenError {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::Unsupported => "current model does not support reasoning effort".to_string(),
            Self::UnknownToken { token, offered } => {
                if offered.is_empty() {
                    format!(
                        "unknown effort level '{token}'; this model has no selectable effort levels"
                    )
                } else {
                    format!(
                        "unknown effort level '{token}'; use one of: {}",
                        offered.join(", ")
                    )
                }
            }
            Self::NoActiveModel => "no active model to apply effort to".to_string(),
        }
    }
}

/// One entry in the current session's Pi-style model scope.
///
/// Scope order defines Ctrl/action cycling order. An optional effort mirrors
/// Pi's `provider/model:effort` pattern and is applied when that row is selected.
#[derive(Debug, Clone, PartialEq)]
pub struct ScopedModel {
    pub model_id: acp::ModelId,
    pub effort: Option<ReasoningEffort>,
}

impl ScopedModel {
    pub fn new(model_id: acp::ModelId, effort: Option<ReasoningEffort>) -> Self {
        Self { model_id, effort }
    }
}

/// Per-agent model state.
#[derive(Debug, Clone, Default)]
pub struct ModelState {
    pub available: IndexMap<acp::ModelId, acp::ModelInfo>,
    pub current: Option<acp::ModelId>,
    pub reasoning_effort: Option<ReasoningEffort>,
    /// Pi persisted default model (`settings.json` defaultProvider/defaultModel),
    /// when known. Distinct from `current`: the selector badges this row `· default`
    /// (Pi parity). Populated from Pi settings hints, not the ACP wire.
    pub default_model: Option<acp::ModelId>,
    /// Pi persisted default thinking level (`settings.json` defaultThinkingLevel),
    /// when known. Selector badges the matching effort row `· default`.
    pub default_thinking_level: Option<ReasoningEffort>,
    /// Session-only Pi scoped-model list. Empty means every available model.
    scoped_models: Vec<ScopedModel>,
    /// External override for the context window size (tokens).
    /// When set, `get_context_window()` returns this instead of
    /// reading from the current model's metadata. Used for subagent
    /// views where SubagentProgress reports the actual window size.
    context_window_override: Option<u64>,
    pub(crate) context_window_selection: Option<u64>,
    /// Set when a `ModelChanged` arrives while a local switch is in flight, so its completion keeps the broadcast selection.
    pub(crate) model_changed_during_switch: bool,
    /// The model the backend routed the current turn to, when it named one other than `current`.
    /// Footer only; `current` stays the user's selection.
    served_model_name: Option<String>,
    /// `initialize` reported `agentCapabilities.promptCapabilities.image`.
    /// External agents (Claude) advertise this instead of per-model `acceptsImages`.
    agent_prompt_images: bool,
    /// Config id of a category-`model` select the agent advertised in place of (or alongside)
    /// `models`. `/model` then sends `session/set_config_option`. `None` keeps `session/set_model`
    /// (native Grok, claude-acp 0.16.2).
    pub model_config_id: Option<String>,
    /// Config id of the standard agent-level thought-level select, when advertised.
    pub thought_level_config_id: Option<String>,
    /// Every config option the agent last advertised (create, load, `config_option_update`).
    /// Claude's settings rows (mode, effort, fast, agent) read these; see `settings::claude`.
    pub config_options: Vec<acp::SessionConfigOption>,
}

impl ModelState {
    pub fn is_empty(&self) -> bool {
        self.available.is_empty()
    }

    /// Display name for the current model.
    pub fn current_model_name(&self) -> Option<String> {
        let current = self.current.as_ref()?;
        if let Some(model_info) = self.available.get(current) {
            Some(model_info.name.clone())
        } else {
            Some(current.0.to_string())
        }
    }

    /// The footer's model label: the served model for a routed turn, else the current model's name.
    pub fn footer_model_name(&self) -> Option<String> {
        self.served_model_name
            .clone()
            .or_else(|| self.current_model_name())
    }

    /// `footer_model_name` with the reasoning effort, which binds to the name rather than the flag row.
    pub fn footer_label(&self) -> Option<String> {
        let name = self.footer_model_name()?;
        Some(match self.reasoning_effort {
            Some(effort) if self.thought_level_config_id.is_some() => format!("{name}:{effort}"),
            Some(effort) => format!("{name} ({effort})"),
            None => name,
        })
    }

    pub fn set_served_model_name(&mut self, display_name: Option<String>) {
        self.served_model_name = display_name;
    }

    /// Machine-readable model ID string for the current model (e.g. "grok-4.5").
    pub fn current_model_id_str(&self) -> Option<&str> {
        Some(self.current.as_ref()?.0.as_ref())
    }

    /// Whether the current model accepts image input, read from the model's `meta` (the ACP extension point, same
    /// source as `totalContextTokens`). Honors an explicit `acceptsImages` bool, else an `inputModalities` array
    /// containing `"image"`. Once the ACP server populates the key, non-vision models get suppressed.
    pub fn set_agent_prompt_images(&mut self, enabled: bool) {
        self.agent_prompt_images = enabled;
    }

    pub fn agent_prompt_images(&self) -> bool {
        self.agent_prompt_images
    }

    pub fn current_model_accepts_images(&self) -> bool {
        if self.agent_prompt_images {
            return true;
        }
        let Some(meta) = self
            .current
            .as_ref()
            .and_then(|id| self.available.get(id))
            .and_then(|info| info.meta.as_ref())
        else {
            return true;
        };
        if let Some(accepts) = meta.get("acceptsImages").and_then(|v| v.as_bool()) {
            return accepts;
        }
        if let Some(modalities) = meta.get("inputModalities").and_then(|v| v.as_array()) {
            return modalities
                .iter()
                .any(|m| m.as_str().is_some_and(|s| s.eq_ignore_ascii_case("image")));
        }
        true
    }

    /// The notice the current model carries in `meta.notice`, if any.
    pub fn current_notice(&self) -> Option<ModelNotice> {
        let info = self.available.get(self.current.as_ref()?)?;
        parse_model_notice_meta(info.meta.as_ref())
    }

    /// Returns the override, else the selection if the current model supports it, else the model default.
    pub fn get_context_window(&self) -> Option<u64> {
        if let Some(window) = self.context_window_override {
            return Some(window);
        }

        let id = self.current.as_ref()?;
        let default = self.model_default_window(id);
        match self.context_window_selection {
            Some(selection)
                if default == Some(selection)
                    || self.context_window_options_for(id).contains(&selection) =>
            {
                Some(selection)
            }
            _ => default,
        }
    }

    /// The window a switch to `id` uses without a pick: the selection if `id` lists it, else its default.
    pub(crate) fn window_after_switch_to(&self, id: &acp::ModelId) -> Option<u64> {
        self.context_window_selection
            .filter(|selection| self.context_window_options_for(id).contains(selection))
            .or_else(|| self.model_default_window(id))
    }

    /// The model's catalog default (`totalContextTokens`).
    pub(crate) fn model_default_window(&self, id: &acp::ModelId) -> Option<u64> {
        self.available
            .get(id)
            .and_then(|info| info.meta.as_ref())
            .and_then(|meta| meta.get("totalContextTokens"))
            .and_then(|value| value.as_u64())
    }

    /// The selectable windows for the current model, empty when the catalog lists none.
    pub fn context_window_options(&self) -> Vec<u64> {
        match self.current.as_ref() {
            Some(id) => self.context_window_options_for(id),
            None => Vec::new(),
        }
    }

    pub(crate) fn context_window_options_for(&self, id: &acp::ModelId) -> Vec<u64> {
        self.available
            .get(id)
            .and_then(|info| parse_context_windows_meta(info.meta.as_ref()))
            .map(|windows| windows.into_iter().map(|w| w.get()).collect())
            .unwrap_or_default()
    }

    /// Override the context window size.
    ///
    /// Used for subagent views where the actual context window is reported
    /// via SubagentProgress and may differ from the inherited model's metadata.
    pub fn override_context_window(&mut self, tokens: u64) {
        self.context_window_override = Some(tokens);
    }

    /// Replace the available-model list. Leaves `current` and
    /// `reasoning_effort` alone — those change only via `/model` / create / load.
    pub fn update_catalog(&mut self, new_available: IndexMap<acp::ModelId, acp::ModelInfo>) {
        self.available = new_available;
        // Pi owns the session scope, but it can only contain models this
        // session actually has.
        self.scoped_models
            .retain(|entry| self.available.contains_key(&entry.model_id));
    }

    /// Replace the session-only scope, preserving first occurrence order and
    /// ignoring catalog ids that are unavailable in this session.
    pub fn set_scoped_models(&mut self, entries: Vec<ScopedModel>) {
        let mut seen = std::collections::HashSet::new();
        self.scoped_models = entries
            .into_iter()
            .filter(|entry| self.available.contains_key(&entry.model_id))
            .filter(|entry| seen.insert(entry.model_id.clone()))
            .collect();
    }

    /// Clear the scope. Pi defines an empty scope as "all available models".
    pub fn clear_scoped_models(&mut self) {
        self.scoped_models.clear();
    }

    pub fn scoped_models(&self) -> &[ScopedModel] {
        &self.scoped_models
    }

    pub fn has_scoped_models(&self) -> bool {
        !self.scoped_models.is_empty()
    }

    pub fn is_model_scoped(&self, model_id: &acp::ModelId) -> bool {
        self.scoped_models
            .iter()
            .any(|entry| &entry.model_id == model_id)
    }

    /// Toggle one catalog model in the session scope. An empty scope means all
    /// models until the first row is selected, matching Pi's scoped selector.
    pub fn toggle_scoped_model(&mut self, model_id: acp::ModelId) {
        if let Some(index) = self
            .scoped_models
            .iter()
            .position(|entry| entry.model_id == model_id)
        {
            self.scoped_models.remove(index);
        } else if self.available.contains_key(&model_id) {
            self.scoped_models.push(ScopedModel::new(model_id, None));
        }
    }

    /// Next model and optional per-scope effort. Empty scope cycles the full
    /// catalog; a current model outside a non-empty scope jumps to its first row.
    pub fn next_model_selection(&self) -> Option<(acp::ModelId, Option<ReasoningEffort>)> {
        if self.scoped_models.is_empty() {
            return self.next_model().map(|model_id| (model_id, None));
        }
        let next_index = self
            .current
            .as_ref()
            .and_then(|current| {
                self.scoped_models
                    .iter()
                    .position(|entry| &entry.model_id == current)
            })
            .map_or(0, |index| (index + 1) % self.scoped_models.len());
        self.scoped_models
            .get(next_index)
            .map(|entry| (entry.model_id.clone(), entry.effort.clone()))
    }

    /// Apply a `config_option_update` (or the options from `session/set_config_option`).
    /// Native catalogs that came from explicit `models` are left alone: those sessions keep
    /// `session/set_model`, and a config-option list would drop effort and context-window meta.
    /// Returns whether the footer or the picker list changed.
    pub fn apply_config_options(&mut self, options: &[acp::SessionConfigOption]) -> bool {
        if self.model_config_id.is_none() && !self.available.is_empty() {
            return false;
        }
        let Some(resolved) = models_or_config_option(None, Some(options)) else {
            return false;
        };
        let incoming: ModelState = Some(resolved).into();
        if incoming.model_config_id.is_none() {
            return false;
        }
        let same_selection = self.current == incoming.current;
        let effort = if incoming.thought_level_config_id.is_some() {
            incoming.reasoning_effort
        } else {
            self.reasoning_effort
        };
        let changed = self.model_config_id != incoming.model_config_id
            || self.thought_level_config_id != incoming.thought_level_config_id
            || self.reasoning_effort != effort
            || self.config_options != incoming.config_options
            || !same_selection
            || catalog_names_differ(&self.available, &incoming.available);
        let window_sel = self.context_window_selection;
        let window_over = self.context_window_override;
        let served = same_selection
            .then(|| self.served_model_name.clone())
            .flatten();
        let images = self.agent_prompt_images;
        let during = self.model_changed_during_switch;
        *self = incoming;
        self.agent_prompt_images = images;
        self.model_changed_during_switch = during;
        self.context_window_override = window_over;
        if same_selection {
            self.reasoning_effort = effort;
            self.context_window_selection = window_sel;
            self.served_model_name = served;
        }
        changed
    }

    /// Set the current model and resolve reasoning effort from catalog meta.
    pub fn set_current(
        &mut self,
        model_id: acp::ModelId,
        effort_override: Option<ReasoningEffort>,
    ) {
        self.current = Some(model_id.clone());
        self.served_model_name = None;
        self.reasoning_effort = effort_override.or_else(|| {
            self.available
                .get(&model_id)
                .and_then(|info| parse_reasoning_effort_meta(info.meta.as_ref()))
        });
    }

    /// The reasoning-effort menu for the current model. Gate-first: an unset or
    /// unsupported model yields no menu; a supported model uses the server list
    /// when present, else the built-in fallback.
    pub fn reasoning_effort_options(&self) -> Vec<ReasoningEffortOption> {
        match self.current.as_ref() {
            Some(id) => self.reasoning_effort_options_for(id),
            None => Vec::new(),
        }
    }

    /// Cycle through the current model's advertised thinking levels.
    ///
    /// Walks weakest → strongest (none → … → xhigh) so Shift+Tab steps reasoning
    /// intensity upward, regardless of the menu's strongest-first display order.
    /// With no current effort the cycle starts at the weakest level.
    pub fn next_reasoning_effort(&self) -> Option<ReasoningEffort> {
        let mut cycle = self.reasoning_effort_options();
        cycle.sort_by(|a, b| a.value.cmp(&b.value));
        let next_index = self
            .reasoning_effort
            .and_then(|current| cycle.iter().position(|option| option.value == current))
            .map_or(0, |index| (index + 1) % cycle.len());
        cycle.get(next_index).map(|option| option.value)
    }

    /// Menu for a specific catalog model id (used by `/model`'s effort phase).
    /// `parse_reasoning_efforts_meta` returns `None` for absent, non-array, or
    /// present-but-unusable lists, so all of those fall back to the built-in menu
    /// exactly as the shell's session picker does.
    ///
    /// The menu is ordered strongest-first (highest effort at the top) regardless
    /// of wire order, so the picker and error listings read highest → lowest.
    /// ([`Self::next_reasoning_effort`]'s Shift+Tab cycle re-sorts to walk weakest
    /// → strongest.)
    pub(crate) fn reasoning_effort_options_for(
        &self,
        id: &acp::ModelId,
    ) -> Vec<ReasoningEffortOption> {
        let Some(info) = self.available.get(id) else {
            return Vec::new();
        };
        if !supports_reasoning_effort_meta(info.meta.as_ref()) {
            return Vec::new();
        }
        let mut options =
            parse_reasoning_efforts_meta(info.meta.as_ref()).unwrap_or_else(legacy_effort_options);
        options.sort_by(|a, b| b.value.cmp(&a.value));
        options
    }

    /// The effort row the pickers highlight when the menu for `id` opens. `None` leaves the cursor on the first row.
    /// Precedence: the session's live effort when `id` is the current model, else the model's `meta.reasoningEffort`,
    /// else the option flagged `default`. A candidate counts only if the menu offers its value.
    pub(crate) fn preselected_effort_option_for(
        &self,
        id: &acp::ModelId,
    ) -> Option<ReasoningEffortOption> {
        let options = self.reasoning_effort_options_for(id);
        let offered = |effort: ReasoningEffort| options.iter().find(|opt| opt.value == effort);
        let live = self
            .reasoning_effort
            .filter(|_| self.current.as_ref() == Some(id));
        let meta_default = self
            .available
            .get(id)
            .and_then(|info| parse_reasoning_effort_meta(info.meta.as_ref()));
        live.and_then(offered)
            .or_else(|| meta_default.and_then(offered))
            .or_else(|| options.iter().find(|opt| opt.default))
            .cloned()
    }

    /// Menu id or label for the current model. No current model: a canonical level only.
    pub fn resolve_effort_token(&self, token: &str) -> Option<ReasoningEffort> {
        match self.current.as_ref() {
            Some(id) => self.resolve_effort_token_for(id, token),
            None => parse_canonical_effort_token(token),
        }
    }

    /// Menu id, menu label, or a canonical level that menu offers.
    pub(crate) fn resolve_effort_token_for(
        &self,
        id: &acp::ModelId,
        token: &str,
    ) -> Option<ReasoningEffort> {
        let options = self.reasoning_effort_options_for(id);
        options
            .iter()
            .find(|opt| opt.id.eq_ignore_ascii_case(token) || opt.label.eq_ignore_ascii_case(token))
            .map(|opt| opt.value)
            .or_else(|| canonical_effort_if_offered(&options, token))
    }

    /// Menu id or a canonical level that menu offers.
    fn resolve_cli_effort_token_for(
        &self,
        id: &acp::ModelId,
        token: &str,
    ) -> Option<ReasoningEffort> {
        let options = self.reasoning_effort_options_for(id);
        options
            .iter()
            .find(|opt| opt.id.eq_ignore_ascii_case(token))
            .map(|opt| opt.value)
            .or_else(|| canonical_effort_if_offered(&options, token))
    }

    fn reject_unknown_effort(
        &self,
        id: &acp::ModelId,
        token: &str,
        resolved: Option<ReasoningEffort>,
    ) -> Result<ReasoningEffort, EffortTokenError> {
        let supports = self
            .available
            .get(id)
            .map(|info| supports_reasoning_effort_meta(info.meta.as_ref()))
            .unwrap_or(false);
        if !supports {
            return Err(EffortTokenError::Unsupported);
        }
        resolved.ok_or_else(|| EffortTokenError::UnknownToken {
            token: token.to_string(),
            offered: self
                .reasoning_effort_options_for(id)
                .into_iter()
                .map(|opt| opt.id)
                .collect(),
        })
    }

    pub(crate) fn resolve_effort_for_model(
        &self,
        id: &acp::ModelId,
        token: &str,
    ) -> Result<ReasoningEffort, EffortTokenError> {
        self.reject_unknown_effort(id, token, self.resolve_effort_token_for(id, token))
    }

    pub(crate) fn resolve_cli_effort_for_model(
        &self,
        id: &acp::ModelId,
        token: &str,
    ) -> Result<ReasoningEffort, EffortTokenError> {
        self.reject_unknown_effort(id, token, self.resolve_cli_effort_token_for(id, token))
    }

    /// Resolve a user-supplied name to a `ModelId` via case-insensitive
    /// ASCII match against the catalog.
    ///
    /// Accepts display name, full `provider::id`, `provider/id`, bare model id,
    /// or the Pi-style `id [provider]` row text (without a trailing `(current)`).
    pub fn resolve_by_name_or_id(&self, query: &str) -> Option<acp::ModelId> {
        let query = query
            .trim()
            .trim_end_matches("(current)")
            .trim()
            .trim_end_matches('✓')
            .trim();
        if query.is_empty() {
            return None;
        }

        // Exact full-key hit first (unique by construction).
        if let Some((id, _)) = self
            .available
            .iter()
            .find(|(id, _)| id.0.as_ref().eq_ignore_ascii_case(query))
        {
            return Some(id.clone());
        }

        // Display name: only when unique across the catalog.
        let mut name_match: Option<acp::ModelId> = None;
        for (id, info) in &self.available {
            if info.name.eq_ignore_ascii_case(query) {
                if name_match.is_some() {
                    name_match = None;
                    break;
                }
                name_match = Some(id.clone());
            }
        }
        if let Some(id) = name_match {
            return Some(id);
        }

        // Pi-style `model-id [provider]` from the picker row.
        if let Some((model_part, provider_part)) = query.rsplit_once('[')
            && let Some(provider) = provider_part.strip_suffix(']')
        {
            let model_part = model_part.trim();
            let provider = provider.trim();
            if !model_part.is_empty() && !provider.is_empty() {
                let key = format!("{provider}::{model_part}");
                if let Some((id, _)) = self
                    .available
                    .iter()
                    .find(|(id, _)| id.0.as_ref().eq_ignore_ascii_case(&key))
                {
                    return Some(id.clone());
                }
            }
        }

        // `provider/id` (slash form used in search / CLI). The model id may
        // itself contain slashes (e.g. Pi `openrouter/stealth/ox-alpha high`),
        // so only the first `/` separates provider from id.
        if let Some((provider, model_id)) = query.split_once('/')
            && !provider.is_empty()
            && !model_id.is_empty()
        {
            let key = format!("{provider}::{model_id}");
            if let Some((id, _)) = self
                .available
                .iter()
                .find(|(id, _)| id.0.as_ref().eq_ignore_ascii_case(&key))
            {
                return Some(id.clone());
            }
        }

        // Bare model id after `::` — only when unique.
        let mut bare_match: Option<acp::ModelId> = None;
        for (id, _) in &self.available {
            let bare =
                id.0.as_ref()
                    .split_once("::")
                    .map(|(_, m)| m)
                    .unwrap_or(id.0.as_ref());
            if bare.eq_ignore_ascii_case(query) {
                if bare_match.is_some() {
                    return None;
                }
                bare_match = Some(id.clone());
            }
        }
        bare_match
    }

    /// Look up the display name for a `ModelId` in the catalog.
    pub fn display_name_for(&self, id: &acp::ModelId) -> String {
        self.available
            .get(id)
            .map(|info| info.name.clone())
            .unwrap_or_else(|| id.0.to_string())
    }

    /// Cycle to the next model.
    pub fn next_model(&self) -> Option<acp::ModelId> {
        if self.available.is_empty() {
            None
        } else if let Some(ref current) = self.current {
            let idx = self.available.get_index_of(current)?;
            let idx = (idx + 1) % self.available.len();
            Some(self.available.get_index(idx)?.0.clone())
        } else {
            Some(self.available.first()?.0.clone())
        }
    }
}

/// Stamped on a catalog synthesized from a `model` config option so the pager sends
/// `session/set_config_option` instead of `session/set_model`.
const MODEL_CONFIG_ID_META: &str = "x.ai/modelConfigId";
const THOUGHT_LEVEL_CONFIG_ID_META: &str = "x.ai/thoughtLevelConfigId";
/// The advertised option list itself, so the settings rows see options the model catalog does not use.
const CONFIG_OPTIONS_META: &str = "x.ai/configOptions";

/// Standard ACP agents may advertise models as a `model`-category select config option (Codex, DSH, claude-agent-acp),
/// or advertise both explicit `models` and a matching `model`-category config option (pi-acp).
/// Use the explicit `models` state when present (attaching config-option metadata when the model-category select lists
/// the same model ids); otherwise build one from the first model-category option (id may differ).
pub fn models_or_config_option(
    models: Option<acp::SessionModelState>,
    config_options: Option<&[acp::SessionConfigOption]>,
) -> Option<acp::SessionModelState> {
    if let Some(mut state) = models {
        if let Some(options) = config_options
            && let Some(option) = advertised_model_option(options)
            && let acp::SessionConfigKind::Select(select) = &option.kind
            && let Some(entries) = config_select_entries(select)
            && !entries.is_empty()
        {
            let explicit_ids: std::collections::HashSet<&str> = state
                .available_models
                .iter()
                .map(|m| m.model_id.0.as_ref())
                .collect();
            let option_ids: std::collections::HashSet<&str> =
                entries.iter().map(|o| o.value.0.as_ref()).collect();
            if explicit_ids == option_ids {
                let meta = state.meta.get_or_insert_default();
                attach_config_option_meta(
                    meta,
                    &mut state.available_models,
                    option.id.0.to_string(),
                    options,
                );
            }
        }
        return Some(state);
    }
    let options = config_options?;
    let option = advertised_model_option(options)?;
    let acp::SessionConfigKind::Select(select) = &option.kind else {
        return None;
    };
    let entries = config_select_entries(select)?;
    if entries.is_empty() {
        return None;
    }
    let current = select.current_value.0.to_string();
    let mut available: Vec<acp::ModelInfo> = entries
        .into_iter()
        .map(|o| acp::ModelInfo::new(o.value.0.to_string(), o.name.clone()))
        .collect();
    // `ModelState` drops a current model that is not in the list, so an agent whose current value is not one of
    // its options (DSH reports `deepseek-v4-flash` but lists `deepseek-flash`) still gets a footer name.
    if !available.iter().any(|m| m.model_id.0.as_ref() == current) {
        available.insert(0, acp::ModelInfo::new(current.clone(), current.clone()));
    }
    let mut meta = acp::Meta::new();
    attach_config_option_meta(&mut meta, &mut available, option.id.0.to_string(), options);
    Some(acp::SessionModelState::new(current, available).meta(meta))
}

fn attach_config_option_meta(
    meta: &mut acp::Meta,
    available: &mut [acp::ModelInfo],
    model_config_id: String,
    config_options: &[acp::SessionConfigOption],
) {
    meta.insert(
        MODEL_CONFIG_ID_META.to_string(),
        serde_json::Value::String(model_config_id),
    );
    if let Ok(value) = serde_json::to_value(config_options) {
        meta.insert(CONFIG_OPTIONS_META.to_string(), value);
    }
    if let Some(thought) = advertised_thought_level_option(config_options)
        && let acp::SessionConfigKind::Select(select) = &thought.kind
        && let Some(effort_options) = thought_level_effort_options(select)
        && let Ok(effort_options_value) = serde_json::to_value(&effort_options)
    {
        meta.insert(
            THOUGHT_LEVEL_CONFIG_ID_META.to_string(),
            serde_json::Value::String(thought.id.0.to_string()),
        );
        let current_effort = parse_canonical_effort_token(select.current_value.0.as_ref());
        for model in available {
            let model_meta = model.meta.get_or_insert_default();
            model_meta.insert(
                "supportsReasoningEffort".to_owned(),
                serde_json::Value::Bool(true),
            );
            model_meta.insert("reasoningEfforts".to_owned(), effort_options_value.clone());
            if let Some(effort) = current_effort {
                model_meta.insert(
                    REASONING_EFFORT_META_KEY.to_owned(),
                    reasoning_effort_meta_value(effort),
                );
            }
        }
    }
}

fn advertised_model_option(
    options: &[acp::SessionConfigOption],
) -> Option<&acp::SessionConfigOption> {
    options.iter().find(|option| {
        matches!(
            option.category,
            Some(acp::SessionConfigOptionCategory::Model)
        )
    })
}

fn advertised_thought_level_option(
    options: &[acp::SessionConfigOption],
) -> Option<&acp::SessionConfigOption> {
    options.iter().find(|option| {
        matches!(
            option.category,
            Some(acp::SessionConfigOptionCategory::ThoughtLevel)
        )
    })
}

fn config_select_entries(
    select: &acp::SessionConfigSelect,
) -> Option<Vec<&acp::SessionConfigSelectOption>> {
    match &select.options {
        acp::SessionConfigSelectOptions::Ungrouped(list) => Some(list.iter().collect()),
        acp::SessionConfigSelectOptions::Grouped(groups) => Some(
            groups
                .iter()
                .flat_map(|group| group.options.iter())
                .collect(),
        ),
        _ => None,
    }
}

fn thought_level_effort_options(
    select: &acp::SessionConfigSelect,
) -> Option<Vec<ReasoningEffortOption>> {
    let options: Vec<_> = config_select_entries(select)?
        .into_iter()
        .filter_map(|option| {
            let value = parse_canonical_effort_token(option.value.0.as_ref())?;
            Some(ReasoningEffortOption {
                id: option.value.0.to_string(),
                value,
                label: option.name.clone(),
                description: option.description.clone(),
                default: false,
            })
        })
        .collect();
    (!options.is_empty()).then_some(options)
}

fn catalog_names_differ(
    left: &IndexMap<acp::ModelId, acp::ModelInfo>,
    right: &IndexMap<acp::ModelId, acp::ModelInfo>,
) -> bool {
    if left.len() != right.len() {
        return true;
    }
    left.iter()
        .zip(right.iter())
        .any(|((id_a, info_a), (id_b, info_b))| id_a != id_b || info_a.name != info_b.name)
}

fn config_id_from_meta(meta: Option<&acp::Meta>, key: &str) -> Option<String> {
    meta?.get(key)?.as_str().map(str::to_owned)
}

/// Which ACP method a `/model` pick sends.
pub(crate) enum ModelSwitchWire {
    SetModel(acp::SetSessionModelRequest),
    SetConfigOption(acp::SetSessionConfigOptionRequest),
}

/// `session/set_config_option` when `model_config_id` is set; otherwise `session/set_model`
/// (effort and context-window meta stay on the set_model path).
pub(crate) fn model_switch_wire(
    session_id: acp::SessionId,
    model_id: &acp::ModelId,
    effort: Option<ReasoningEffort>,
    context_window: Option<std::num::NonZeroU64>,
    model_config_id: Option<&str>,
    thought_level_config_id: Option<&str>,
) -> ModelSwitchWire {
    if let (Some(config_id), Some(effort)) = (thought_level_config_id, effort) {
        return ModelSwitchWire::SetConfigOption(acp::SetSessionConfigOptionRequest::new(
            session_id,
            config_id.to_owned(),
            acp::SessionConfigValueId::new(effort.as_ref().to_owned()),
        ));
    }
    if let Some(config_id) = model_config_id {
        return ModelSwitchWire::SetConfigOption(acp::SetSessionConfigOptionRequest::new(
            session_id,
            config_id.to_owned(),
            acp::SessionConfigValueId::new(model_id.0.to_string()),
        ));
    }
    let mut meta = effort.map(|eff| {
        let mut m = acp::Meta::new();
        m.insert(
            REASONING_EFFORT_META_KEY.to_string(),
            reasoning_effort_meta_value(eff),
        );
        m
    });
    if let Some(window) = context_window {
        meta.get_or_insert_default().insert(
            CONTEXT_WINDOW_META_KEY.to_owned(),
            context_window_meta_value(window),
        );
    }
    ModelSwitchWire::SetModel(
        acp::SetSessionModelRequest::new(session_id, model_id.clone()).meta(meta),
    )
}

/// The requests one model pick sends, in order. An agent that advertises both a `model` and a
/// `thought_level` select (claude-agent-acp) needs the model first, then the effort: a model switch
/// can reset the effort, and `model_switch_wire` alone sends only the effort when one is chosen.
pub(crate) fn model_switch_wires(
    session_id: acp::SessionId,
    model_id: &acp::ModelId,
    effort: Option<ReasoningEffort>,
    context_window: Option<std::num::NonZeroU64>,
    model_config_id: Option<&str>,
    thought_level_config_id: Option<&str>,
) -> Vec<ModelSwitchWire> {
    if let (Some(_), Some(_), Some(_)) = (model_config_id, thought_level_config_id, effort) {
        return vec![
            model_switch_wire(session_id.clone(), model_id, None, None, model_config_id, None),
            model_switch_wire(session_id, model_id, effort, None, None, thought_level_config_id),
        ];
    }
    vec![model_switch_wire(
        session_id,
        model_id,
        effort,
        context_window,
        model_config_id,
        thought_level_config_id,
    )]
}

impl From<Option<acp::SessionModelState>> for ModelState {
    fn from(state: Option<acp::SessionModelState>) -> Self {
        state
            .map(|state| {
                let mut models = IndexMap::new();
                for model in state.available_models {
                    models.insert(model.model_id.clone(), model);
                }
                let current_model = models
                    .contains_key(&state.current_model_id)
                    .then_some(state.current_model_id);
                let reasoning_effort = current_model
                    .as_ref()
                    .and_then(|id| models.get(id))
                    .and_then(|info| parse_reasoning_effort_meta(info.meta.as_ref()));
                let context_window_selection = current_model
                    .as_ref()
                    .and_then(|id| models.get(id))
                    .and_then(|info| parse_context_window_meta(info.meta.as_ref()))
                    .map(std::num::NonZeroU64::get);
                let model_config_id =
                    config_id_from_meta(state.meta.as_ref(), MODEL_CONFIG_ID_META);
                let thought_level_config_id =
                    config_id_from_meta(state.meta.as_ref(), THOUGHT_LEVEL_CONFIG_ID_META);
                let config_options = state
                    .meta
                    .as_ref()
                    .and_then(|meta| meta.get(CONFIG_OPTIONS_META))
                    .and_then(|value| serde_json::from_value(value.clone()).ok())
                    .unwrap_or_default();
                Self {
                    available: models,
                    current: current_model,
                    reasoning_effort,
                    default_model: None,
                    default_thinking_level: None,
                    scoped_models: Vec::new(),
                    context_window_override: None,
                    context_window_selection,
                    model_changed_during_switch: false,
                    served_model_name: None,
                    agent_prompt_images: false,
                    model_config_id,
                    thought_level_config_id,
                    config_options,
                }
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn models_fall_back_to_the_model_config_option() {
        let option = acp::SessionConfigOption::select(
            "model",
            "Model",
            "m2",
            vec![
                acp::SessionConfigSelectOption::new("m1", "Model One"),
                acp::SessionConfigSelectOption::new("m2", "Model Two"),
            ],
        )
        .category(acp::SessionConfigOptionCategory::Model);
        let state = models_or_config_option(None, Some(&[option]))
            .expect("config option should yield model state");
        assert_eq!(state.current_model_id.0.as_ref(), "m2");
        assert_eq!(state.available_models.len(), 2);
        let model_state: ModelState = Some(state).into();
        assert_eq!(model_state.footer_label(), Some("Model Two".to_owned()));
        assert_eq!(model_state.model_config_id.as_deref(), Some("model"));
    }

    #[test]
    fn grouped_model_option_from_the_wire_yields_state() {
        let option: acp::SessionConfigOption = serde_json::from_value(serde_json::json!({
            "id": "model", "type": "select", "name": "Model", "category": "model",
            "currentValue": "deepseek-official/deepseek-v4-flash",
            "options": [{"group": "deepseek-official", "name": "DeepSeek", "options": [
                {"value": "deepseek-official/deepseek-flash", "name": "DeepSeek-V41-Flash"},
                {"value": "deepseek-official/deepseek-v4-pro", "name": "DeepSeek-V4-Pro"}]}]
        }))
        .expect("wire option parses");
        let state = models_or_config_option(None, Some(&[option])).expect("state");
        assert_eq!(
            state.available_models.len(),
            3,
            "current value is added when unlisted"
        );
        let model_state: ModelState = Some(state).into();
        assert_eq!(
            model_state.footer_label(),
            Some("deepseek-official/deepseek-v4-flash".to_owned())
        );
    }

    #[test]
    fn explicit_models_win_over_the_config_option() {
        let explicit = acp::SessionModelState::new("x", vec![acp::ModelInfo::new("x", "X")]);
        let option = acp::SessionConfigOption::select(
            "model",
            "Model",
            "m1",
            vec![acp::SessionConfigSelectOption::new("m1", "One")],
        )
        .category(acp::SessionConfigOptionCategory::Model);
        let got = models_or_config_option(Some(explicit), Some(&[option])).unwrap();
        assert_eq!(got.current_model_id.0.as_ref(), "x");
    }

    #[test]
    fn explicit_models_with_same_config_option_ids_use_config_option_switch() {
        let mut model_meta = acp::Meta::new();
        model_meta.insert("custom".to_owned(), serde_json::Value::Bool(true));
        let mut m2 = acp::ModelInfo::new("m2", "Explicit Two");
        m2.meta = Some(model_meta);
        let explicit = acp::SessionModelState::new(
            "m2",
            vec![m2, acp::ModelInfo::new("m1", "Explicit One")],
        );
        let option = acp::SessionConfigOption::select(
            "model",
            "Model",
            "m1",
            vec![
                acp::SessionConfigSelectOption::new("m1", "One"),
                acp::SessionConfigSelectOption::new("m2", "Two"),
            ],
        )
        .category(acp::SessionConfigOptionCategory::Model);
        let got = models_or_config_option(Some(explicit), Some(&[option])).unwrap();
        let names: Vec<&str> = got
            .available_models
            .iter()
            .map(|m| m.name.as_str())
            .collect();
        assert_eq!(names, vec!["Explicit Two", "Explicit One"]);
        assert_eq!(
            got.available_models[0]
                .meta
                .as_ref()
                .and_then(|m| m.get("custom")),
            Some(&serde_json::Value::Bool(true))
        );
        let model_id = got.current_model_id.clone();
        let state: ModelState = Some(got).into();
        assert_eq!(state.model_config_id.as_deref(), Some("model"));
        assert_eq!(state.current_model_name().as_deref(), Some("Explicit Two"));
        assert_eq!(state.config_options.len(), 1);
        let wire = model_switch_wire(
            acp::SessionId::new("s1"),
            &model_id,
            None,
            None,
            state.model_config_id.as_deref(),
            state.thought_level_config_id.as_deref(),
        );
        assert!(matches!(wire, ModelSwitchWire::SetConfigOption(_)));
    }

    #[test]
    fn explicit_models_with_different_config_option_ids_keep_set_model() {
        let explicit = acp::SessionModelState::new(
            "m1",
            vec![
                acp::ModelInfo::new("m1", "Explicit One"),
                acp::ModelInfo::new("m2", "Explicit Two"),
            ],
        );
        let option = acp::SessionConfigOption::select(
            "model",
            "Model",
            "m1",
            vec![
                acp::SessionConfigSelectOption::new("m1", "One"),
                acp::SessionConfigSelectOption::new("m3", "Three"),
            ],
        )
        .category(acp::SessionConfigOptionCategory::Model);
        let got = models_or_config_option(Some(explicit), Some(&[option])).unwrap();
        let model_id = got.current_model_id.clone();
        let state: ModelState = Some(got).into();
        assert!(state.model_config_id.is_none());
        assert_eq!(state.current_model_name().as_deref(), Some("Explicit One"));
        let wire = model_switch_wire(
            acp::SessionId::new("s1"),
            &model_id,
            None,
            None,
            state.model_config_id.as_deref(),
            state.thought_level_config_id.as_deref(),
        );
        assert!(matches!(wire, ModelSwitchWire::SetModel(_)));
    }

    #[test]
    fn no_models_and_no_model_option_stays_none() {
        assert!(models_or_config_option(None, None).is_none());
        let other = acp::SessionConfigOption::select(
            "mode",
            "Mode",
            "a",
            vec![acp::SessionConfigSelectOption::new("a", "A")],
        )
        .category(acp::SessionConfigOptionCategory::Mode);
        assert!(models_or_config_option(None, Some(&[other])).is_none());
    }

    #[test]
    fn model_category_option_with_a_nonstandard_id_builds_catalog_and_switch_route() {
        let option = acp::SessionConfigOption::select(
            "persona",
            "Model",
            "m2",
            vec![
                acp::SessionConfigSelectOption::new("m1", "Model One"),
                acp::SessionConfigSelectOption::new("m2", "Model Two"),
            ],
        )
        .category(acp::SessionConfigOptionCategory::Model);
        let state = models_or_config_option(None, Some(&[option]))
            .expect("model-category option should yield model state");
        let model_state: ModelState = Some(state).into();
        assert_eq!(model_state.model_config_id.as_deref(), Some("persona"));
        assert_eq!(model_state.footer_label().as_deref(), Some("Model Two"));
        let wire = model_switch_wire(
            acp::SessionId::new("sess-1"),
            &acp::ModelId::new(Arc::from("m1")),
            None,
            None,
            model_state.model_config_id.as_deref(),
            model_state.thought_level_config_id.as_deref(),
        );
        let ModelSwitchWire::SetConfigOption(req) = wire else {
            panic!("expected set_config_option");
        };
        assert_eq!(req.config_id.0.as_ref(), "persona");
    }

    #[test]
    fn thought_level_option_drives_effort_footer_and_wire() {
        let model = acp::SessionConfigOption::select(
            "model",
            "Model",
            "deepseek-v4-flash",
            vec![acp::SessionConfigSelectOption::new(
                "deepseek-v4-flash",
                "DeepSeek V4 Flash",
            )],
        )
        .category(acp::SessionConfigOptionCategory::Model);
        let thought = acp::SessionConfigOption::select(
            "thought_level",
            "Thought level",
            "xhigh",
            vec![
                acp::SessionConfigSelectOption::new("high", "High"),
                acp::SessionConfigSelectOption::new("xhigh", "Extra high"),
            ],
        )
        .category(acp::SessionConfigOptionCategory::ThoughtLevel);
        let state = models_or_config_option(None, Some(&[model, thought])).unwrap();
        let model_state: ModelState = Some(state).into();
        assert_eq!(
            model_state.thought_level_config_id.as_deref(),
            Some("thought_level")
        );
        assert_eq!(model_state.reasoning_effort, Some(ReasoningEffort::Xhigh));
        assert_eq!(
            model_state.footer_label().as_deref(),
            Some("DeepSeek V4 Flash:xhigh")
        );
        let wire = model_switch_wire(
            acp::SessionId::new("sess-1"),
            model_state.current.as_ref().unwrap(),
            Some(ReasoningEffort::High),
            None,
            model_state.model_config_id.as_deref(),
            model_state.thought_level_config_id.as_deref(),
        );
        let ModelSwitchWire::SetConfigOption(req) = wire else {
            panic!("expected thought-level set_config_option");
        };
        assert_eq!(req.config_id.0.as_ref(), "thought_level");
        assert_eq!(req.value.as_value_id().unwrap().0.as_ref(), "high");
    }

    #[test]
    fn model_pick_with_effort_sends_model_then_effort() {
        let wires = model_switch_wires(
            acp::SessionId::new("sess-1"),
            &acp::ModelId::new(Arc::from("haiku")),
            Some(ReasoningEffort::High),
            None,
            Some("model"),
            Some("effort"),
        );
        let ids: Vec<String> = wires
            .iter()
            .map(|w| match w {
                ModelSwitchWire::SetConfigOption(req) => req.config_id.0.to_string(),
                ModelSwitchWire::SetModel(_) => "set_model".to_owned(),
            })
            .collect();
        assert_eq!(ids, ["model", "effort"]);
    }

    #[test]
    fn advertised_model_option_serializes_set_config_option() {
        let session_id = acp::SessionId::new("sess-1");
        let model_id = acp::ModelId::new(Arc::from("sonnet"));
        let wire = model_switch_wire(session_id, &model_id, None, None, Some("model"), None);
        let ModelSwitchWire::SetConfigOption(req) = wire else {
            panic!("expected set_config_option");
        };
        let json = serde_json::to_value(&req).expect("serialize");
        assert_eq!(
            json,
            serde_json::json!({
                "sessionId": "sess-1",
                "configId": "model",
                "value": "sonnet",
            })
        );
    }

    #[test]
    fn absent_model_option_serializes_set_model() {
        let session_id = acp::SessionId::new("sess-1");
        let model_id = acp::ModelId::new(Arc::from("grok-4"));
        let wire = model_switch_wire(session_id, &model_id, None, None, None, None);
        let ModelSwitchWire::SetModel(req) = wire else {
            panic!("expected set_model");
        };
        let json = serde_json::to_value(&req).expect("serialize");
        assert_eq!(json["sessionId"], "sess-1");
        assert_eq!(json["modelId"], "grok-4");
        assert!(json.get("configId").is_none());
    }

    #[test]
    fn config_option_update_moves_the_footer() {
        let option = acp::SessionConfigOption::select(
            "model",
            "Model",
            "fable",
            vec![
                acp::SessionConfigSelectOption::new("fable", "Fable 5.1"),
                acp::SessionConfigSelectOption::new("sonnet", "Sonnet 5.5"),
            ],
        )
        .category(acp::SessionConfigOptionCategory::Model);
        let mut state: ModelState = models_or_config_option(None, Some(&[option])).into();
        assert_eq!(state.footer_label().as_deref(), Some("Fable 5.1"));
        let updated = acp::SessionConfigOption::select(
            "model",
            "Model",
            "sonnet",
            vec![
                acp::SessionConfigSelectOption::new("fable", "Fable 5.1"),
                acp::SessionConfigSelectOption::new("sonnet", "Sonnet 5.5"),
            ],
        )
        .category(acp::SessionConfigOptionCategory::Model);
        assert!(state.apply_config_options(&[updated]));
        assert_eq!(state.footer_label().as_deref(), Some("Sonnet 5.5"));
        assert_eq!(state.model_config_id.as_deref(), Some("model"));
    }

    #[test]
    fn config_option_update_moves_thought_level_without_changing_model() {
        let make_options = |level: &str| {
            vec![
                acp::SessionConfigOption::select(
                    "model",
                    "Model",
                    "m1",
                    vec![acp::SessionConfigSelectOption::new("m1", "Model One")],
                )
                .category(acp::SessionConfigOptionCategory::Model),
                acp::SessionConfigOption::select(
                    "thought_level",
                    "Thought level",
                    level.to_owned(),
                    vec![
                        acp::SessionConfigSelectOption::new("high", "High"),
                        acp::SessionConfigSelectOption::new("xhigh", "Extra high"),
                    ],
                )
                .category(acp::SessionConfigOptionCategory::ThoughtLevel),
            ]
        };
        let mut state: ModelState =
            models_or_config_option(None, Some(&make_options("xhigh"))).into();
        assert_eq!(state.footer_label().as_deref(), Some("Model One:xhigh"));
        assert!(state.apply_config_options(&make_options("high")));
        assert_eq!(state.current_model_id_str(), Some("m1"));
        assert_eq!(state.footer_label().as_deref(), Some("Model One:high"));
    }

    #[test]
    fn explicit_catalog_ignores_config_option_update() {
        let mut state = sample_models();
        assert!(state.model_config_id.is_none());
        let option = acp::SessionConfigOption::select(
            "model",
            "Model",
            "sonnet",
            vec![acp::SessionConfigSelectOption::new("sonnet", "Sonnet")],
        )
        .category(acp::SessionConfigOptionCategory::Model);
        assert!(!state.apply_config_options(&[option]));
        assert_eq!(state.footer_label().as_deref(), Some("Model A"));
        assert!(state.model_config_id.is_none());
    }

    fn sample_models() -> ModelState {
        let mut state = ModelState::default();
        let id_a = acp::ModelId::new(Arc::from("model-a"));
        let id_b = acp::ModelId::new(Arc::from("model-b"));
        state.available.insert(
            id_a.clone(),
            acp::ModelInfo::new(id_a.clone(), "Model A".to_string()),
        );
        state.available.insert(
            id_b.clone(),
            acp::ModelInfo::new(id_b.clone(), "Model B".to_string()),
        );
        state.current = Some(id_a);
        state
    }

    #[test]
    fn scoped_cycle_uses_scope_order_and_starts_first_when_current_is_outside() {
        let mut state = sample_models();
        let id_a = acp::ModelId::new(Arc::from("model-a"));
        let id_b = acp::ModelId::new(Arc::from("model-b"));
        state.current = Some(acp::ModelId::new(Arc::from("outside")));
        state.set_scoped_models(vec![
            ScopedModel::new(id_b.clone(), None),
            ScopedModel::new(id_a.clone(), None),
        ]);
        assert_eq!(state.next_model_selection(), Some((id_b.clone(), None)));
        state.current = Some(id_b);
        assert_eq!(state.next_model_selection(), Some((id_a, None)));
    }

    #[test]
    fn scoped_toggle_adds_and_removes_catalog_model() {
        let mut state = sample_models();
        let id_a = acp::ModelId::new(Arc::from("model-a"));
        state.toggle_scoped_model(id_a.clone());
        assert!(state.is_model_scoped(&id_a));
        state.toggle_scoped_model(id_a.clone());
        assert!(!state.is_model_scoped(&id_a));
        state.toggle_scoped_model(acp::ModelId::new(Arc::from("missing")));
        assert!(!state.has_scoped_models());
    }

    #[test]
    fn scoped_cycle_carries_per_model_effort() {
        let mut state = sample_models();
        let id_b = acp::ModelId::new(Arc::from("model-b"));
        let effort: ReasoningEffort = "high".parse().unwrap();
        state.set_scoped_models(vec![ScopedModel::new(id_b.clone(), Some(effort.clone()))]);
        assert_eq!(state.next_model_selection(), Some((id_b, Some(effort))));
    }

    #[test]
    fn scoped_models_dedupe_unknown_ids_and_clear_to_all() {
        let mut state = sample_models();
        let id_a = acp::ModelId::new(Arc::from("model-a"));
        state.set_scoped_models(vec![
            ScopedModel::new(id_a.clone(), None),
            ScopedModel::new(acp::ModelId::new(Arc::from("missing")), None),
            ScopedModel::new(id_a.clone(), Some("low".parse().unwrap())),
        ]);
        assert_eq!(state.scoped_models().len(), 1);
        assert_eq!(state.scoped_models()[0].model_id, id_a.clone());
        state.clear_scoped_models();
        assert!(!state.has_scoped_models());
        state.current = None;
        assert_eq!(state.next_model_selection(), Some((id_a, None)));
    }

    #[test]
    fn catalog_update_prunes_missing_scoped_models() {
        let mut state = sample_models();
        let id_a = acp::ModelId::new(Arc::from("model-a"));
        let id_b = acp::ModelId::new(Arc::from("model-b"));
        state.set_scoped_models(vec![
            ScopedModel::new(id_a, None),
            ScopedModel::new(id_b.clone(), None),
        ]);
        let mut refreshed = IndexMap::new();
        refreshed.insert(
            id_b.clone(),
            acp::ModelInfo::new(id_b.clone(), "Model B".to_string()),
        );
        state.update_catalog(refreshed);
        assert_eq!(state.scoped_models().len(), 1);
        assert_eq!(state.scoped_models()[0].model_id, id_b);
    }

    #[test]
    fn test_current_model_name() {
        let state = sample_models();
        assert_eq!(state.current_model_name(), Some("Model A".to_string()));
    }

    #[test]
    fn test_next_model_cycles() {
        let state = sample_models();
        let next = state.next_model().unwrap();
        assert_eq!(next.0.as_ref(), "model-b");
    }

    #[test]
    fn test_next_model_wraps() {
        let mut state = sample_models();
        state.current = Some(acp::ModelId::new(Arc::from("model-b")));
        let next = state.next_model().unwrap();
        assert_eq!(next.0.as_ref(), "model-a");
    }

    #[test]
    fn test_empty_state() {
        let state = ModelState::default();
        assert!(state.is_empty());
        assert!(state.current_model_name().is_none());
        assert!(state.next_model().is_none());
    }

    #[test]
    fn footer_shows_the_served_model_until_the_selection_changes() {
        let mut state = sample_models();
        assert_eq!(Some("Model A".to_string()), state.footer_model_name());

        state.set_served_model_name(Some("Model Z".to_string()));
        assert_eq!(
            Some("Model Z".to_string()),
            state.footer_model_name(),
            "the footer names the served model"
        );
        assert_eq!(
            Some("Model A".to_string()),
            state.current_model_name(),
            "the selection is unchanged"
        );

        state.set_current(acp::ModelId::new(Arc::from("model-b")), None);
        assert_eq!(
            Some("Model B".to_string()),
            state.footer_model_name(),
            "a model switch drops the served label"
        );
    }

    #[test]
    fn footer_label_attaches_the_effort_only_to_a_name() {
        let mut state = sample_models();
        state.reasoning_effort = Some(ReasoningEffort::High);
        assert_eq!(Some("Model A (high)".to_owned()), state.footer_label());

        state.current = None;
        assert_eq!(None, state.footer_label(), "no name, no effort");
    }

    #[test]
    fn accepts_images_defaults_true_when_meta_absent() {
        // No current model, empty meta, and a meta without the key all default
        // permissive — correct today and a no-op until the server populates it.
        assert!(ModelState::default().current_model_accepts_images());
        assert!(state_with_meta(None).current_model_accepts_images());
        assert!(
            state_with_meta(Some(serde_json::json!({ "totalContextTokens": 256000 })))
                .current_model_accepts_images()
        );
    }

    #[test]
    fn reasoning_effort_options_renders_server_list() {
        let state = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
            "reasoningEfforts": [
                { "id": "balanced", "value": "medium", "label": "Balanced" },
                { "id": "deep", "value": "xhigh", "label": "Deep", "description": "Max" },
            ],
        })));
        let opts = state.reasoning_effort_options();
        assert_eq!(opts.len(), 2);
        // The menu is strongest-first even though the wire list is weakest-first.
        assert_eq!(opts[0].id, "deep");
        assert_eq!(opts[0].value, ReasoningEffort::Xhigh);
        assert_eq!(opts[0].description.as_deref(), Some("Max"));
        assert_eq!(opts[1].id, "balanced");
        assert_eq!(opts[1].label, "Balanced");
        assert_eq!(opts[1].value, ReasoningEffort::Medium);
    }

    #[test]
    fn next_reasoning_effort_cycles_current_model_options() {
        let mut state = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
            "reasoningEfforts": [
                { "id": "off", "value": "none", "label": "Off" },
                { "id": "low", "value": "low", "label": "Low" },
                { "id": "high", "value": "high", "label": "High" },
            ],
        })));

        // Cycling walks weakest → strongest regardless of the menu's
        // strongest-first display order.
        assert_eq!(state.next_reasoning_effort(), Some(ReasoningEffort::None));
        state.reasoning_effort = Some(ReasoningEffort::None);
        assert_eq!(state.next_reasoning_effort(), Some(ReasoningEffort::Low));
        state.reasoning_effort = Some(ReasoningEffort::Low);
        assert_eq!(state.next_reasoning_effort(), Some(ReasoningEffort::High));
        state.reasoning_effort = Some(ReasoningEffort::High);
        assert_eq!(state.next_reasoning_effort(), Some(ReasoningEffort::None));
    }

    #[test]
    fn reasoning_effort_options_gate_first_empty_when_unsupported() {
        // No current model → empty.
        assert!(ModelState::default().reasoning_effort_options().is_empty());
        // Current model that does not support effort → empty (even with a list).
        let state = state_with_meta(Some(serde_json::json!({
            "reasoningEfforts": [{ "value": "high" }],
        })));
        assert!(state.reasoning_effort_options().is_empty());
    }

    #[test]
    fn reasoning_effort_options_falls_back_to_builtin_menu() {
        // Supported but no server list → today's four-row built-in menu.
        let state = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
        })));
        let ids: Vec<_> = state
            .reasoning_effort_options()
            .into_iter()
            .map(|o| o.id)
            .collect();
        assert_eq!(ids, ["xhigh", "high", "medium", "low"]);
    }

    #[test]
    fn reasoning_effort_options_falls_back_when_list_present_but_unusable() {
        // Matches the shell picker: an explicit empty list, and a list where every
        // entry skip-invalidated under version skew, both fall back to the built-in
        // menu rather than silently vanishing.
        for meta in [
            serde_json::json!({ "supportsReasoningEffort": true, "reasoningEfforts": [] }),
            serde_json::json!({
                "supportsReasoningEffort": true,
                "reasoningEfforts": [{ "value": "quantum" }],
            }),
        ] {
            let ids: Vec<_> = state_with_meta(Some(meta.clone()))
                .reasoning_effort_options()
                .into_iter()
                .map(|o| o.id)
                .collect();
            assert_eq!(ids, ["xhigh", "high", "medium", "low"], "for meta {meta}");
        }
    }

    #[test]
    fn resolve_effort_token_maps_remap_id_to_canonical_value() {
        let state = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
            "reasoningEfforts": [
                { "id": "deep", "value": "xhigh", "label": "Deep" },
                { "id": "high", "value": "high", "label": "High" },
            ],
        })));
        // Design-2 remap: the typed id resolves to its canonical wire value.
        assert_eq!(
            state.resolve_effort_token("deep"),
            Some(ReasoningEffort::Xhigh)
        );
        assert_eq!(
            state.resolve_effort_token("DEEP"),
            Some(ReasoningEffort::Xhigh)
        );
        // Canonical level offered by the menu is accepted by value.
        assert_eq!(
            state.resolve_effort_token("high"),
            Some(ReasoningEffort::High)
        );
        // Levels the model does not offer (none/minimal on 4.5-style menus)
        // are rejected — better than a server-side 400.
        assert!(state.resolve_effort_token("minimal").is_none());
        assert!(state.resolve_effort_token("none").is_none());
        assert!(state.resolve_effort_token("bogus").is_none());
    }

    #[test]
    fn resolve_effort_token_accepts_menu_label() {
        let state = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
            "reasoningEfforts": [{ "value": "xhigh", "label": "Extra High" }],
        })));
        assert_eq!(
            state.resolve_effort_token("Extra High"),
            Some(ReasoningEffort::Xhigh)
        );
        let id = state.current.as_ref().unwrap();
        assert!(
            state
                .resolve_cli_effort_for_model(id, "Extra High")
                .is_err()
        );
        assert_eq!(
            state.resolve_cli_effort_for_model(id, "xhigh").unwrap(),
            ReasoningEffort::Xhigh
        );
    }

    #[test]
    fn resolve_effort_token_accepts_none_only_when_menu_offers_it() {
        let with_none = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
            "reasoningEfforts": [
                { "value": "none", "label": "None", "default": true },
                { "value": "high", "label": "High" },
            ],
        })));
        assert_eq!(
            with_none.resolve_effort_token("none"),
            Some(ReasoningEffort::None)
        );

        let without_none = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
            "reasoningEfforts": [
                { "value": "high", "label": "High", "default": true },
                { "value": "low", "label": "Low" },
            ],
        })));
        assert!(without_none.resolve_effort_token("none").is_none());
        let err = without_none
            .resolve_effort_for_model(without_none.current.as_ref().unwrap(), "none")
            .unwrap_err();
        assert_eq!(
            err,
            EffortTokenError::UnknownToken {
                token: "none".to_string(),
                offered: vec!["high".to_string(), "low".to_string()],
            }
        );
        // Error copy must list only this model's options — never hardcode
        // none/minimal/… as offered values (the rejected token may still appear
        // quoted in "unknown effort level '…'").
        let msg = err.message();
        assert!(msg.contains("use one of: high, low"), "msg={msg}");
        let offered_half = msg
            .split_once("; ")
            .map(|(_, rest)| rest)
            .expect("message should have '; ' separator");
        assert!(
            !offered_half.contains("none"),
            "must not advertise blocked level: {msg}"
        );
        assert!(
            !offered_half.contains("minimal"),
            "must not advertise blocked level: {msg}"
        );
        assert!(
            !msg.contains("unset"),
            "unset is log-only, not a user token: {msg}"
        );
    }

    #[test]
    fn preselected_effort_option_follows_live_then_meta_then_default_flag() {
        let menu = serde_json::json!([
            { "value": "xhigh" },
            { "value": "high", "default": true },
            { "value": "medium" },
            { "value": "low" },
        ]);
        let preselected_id = |state: &ModelState| {
            state
                .preselected_effort_option_for(&acp::ModelId::new(Arc::from("m")))
                .map(|option| option.id)
        };

        let mut state = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
            "reasoningEffort": "medium",
            "reasoningEfforts": menu.clone(),
        })));
        state.reasoning_effort = Some(ReasoningEffort::Low);
        assert_eq!(Some("low".to_owned()), preselected_id(&state));

        // Not the current model: the live effort no longer applies, so meta wins
        state.current = None;
        assert_eq!(Some("medium".to_owned()), preselected_id(&state));

        let state = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
            "reasoningEfforts": menu,
        })));
        assert_eq!(Some("high".to_owned()), preselected_id(&state));

        // A meta level the menu does not offer is skipped, and without a default flag nothing is preselected
        let state = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
            "reasoningEffort": "none",
            "reasoningEfforts": [{ "value": "xhigh" }, { "value": "high" }],
        })));
        assert_eq!(None, preselected_id(&state));

        // Built-in fallback menu: its rows never carry `default`, so meta is the only source
        let state = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
            "reasoningEffort": "high",
        })));
        assert_eq!(Some("high".to_owned()), preselected_id(&state));
    }

    #[test]
    fn resolve_effort_token_legacy_menu_rejects_none() {
        // supportsReasoningEffort without a server list → built-in low..xhigh.
        let state = state_with_meta(Some(serde_json::json!({
            "supportsReasoningEffort": true,
        })));
        assert!(state.resolve_effort_token("none").is_none());
        assert!(state.resolve_effort_token("minimal").is_none());
        assert_eq!(
            state.resolve_effort_token("low"),
            Some(ReasoningEffort::Low)
        );
    }

    #[test]
    fn selected_context_window_applies_only_while_supported() {
        let mut state = state_with_meta(Some(serde_json::json!({
            "totalContextTokens": 256_000,
            "contextWindows": [256_000, 500_000],
        })));

        assert_eq!(state.context_window_options(), vec![256_000, 500_000]);
        assert_eq!(state.get_context_window(), Some(256_000));

        state.context_window_selection = Some(500_000);
        assert_eq!(state.get_context_window(), Some(500_000));

        state.context_window_selection = Some(1_000_000);
        assert_eq!(state.get_context_window(), Some(256_000));

        state.override_context_window(64_000);
        assert_eq!(state.get_context_window(), Some(64_000));
    }

    #[test]
    fn agent_prompt_image_capability_overrides_a_model_that_refuses_images() {
        let mut state = state_with_meta(Some(serde_json::json!({ "acceptsImages": false })));
        assert!(!state.current_model_accepts_images());
        state.set_agent_prompt_images(true);
        assert!(state.current_model_accepts_images());
    }

    #[test]
    fn accepts_images_honors_explicit_meta() {
        assert!(
            !state_with_meta(Some(serde_json::json!({ "acceptsImages": false })))
                .current_model_accepts_images()
        );
        assert!(
            state_with_meta(Some(serde_json::json!({ "acceptsImages": true })))
                .current_model_accepts_images()
        );
        // inputModalities array form.
        assert!(
            state_with_meta(Some(
                serde_json::json!({ "inputModalities": ["text", "image"] })
            ))
            .current_model_accepts_images()
        );
        assert!(
            !state_with_meta(Some(serde_json::json!({ "inputModalities": ["text"] })))
                .current_model_accepts_images()
        );
    }

    #[test]
    fn resolve_by_name_or_id_accepts_provider_forms() {
        let mut state = ModelState::default();
        let id = acp::ModelId::new(Arc::from("anthropic::claude-haiku-4-5"));
        state.available.insert(
            id.clone(),
            acp::ModelInfo::new(id.clone(), "Claude Haiku 4.5".to_string()),
        );

        assert_eq!(
            state.resolve_by_name_or_id("Claude Haiku 4.5").as_ref(),
            Some(&id)
        );
        assert_eq!(
            state
                .resolve_by_name_or_id("anthropic::claude-haiku-4-5")
                .as_ref(),
            Some(&id)
        );
        assert_eq!(
            state
                .resolve_by_name_or_id("anthropic/claude-haiku-4-5")
                .as_ref(),
            Some(&id)
        );
        assert_eq!(
            state
                .resolve_by_name_or_id("claude-haiku-4-5 [anthropic]")
                .as_ref(),
            Some(&id)
        );
        assert_eq!(
            state
                .resolve_by_name_or_id("claude-haiku-4-5 [anthropic] (current)")
                .as_ref(),
            Some(&id)
        );
        assert_eq!(
            state.resolve_by_name_or_id("claude-haiku-4-5").as_ref(),
            Some(&id)
        );
    }

    #[test]
    fn resolve_by_name_or_id_accepts_multi_slash_provider_id() {
        // Pi model ids may themselves contain slashes
        // (e.g. `openrouter/stealth/ox-alpha high` → catalog key
        // `openrouter::stealth/ox-alpha high`). Only the first `/` splits.
        let mut state = ModelState::default();
        let id = acp::ModelId::new(Arc::from("openrouter::stealth/ox-alpha high"));
        state.available.insert(
            id.clone(),
            acp::ModelInfo::new(id.clone(), "OX Alpha High".to_string()),
        );

        assert_eq!(
            state
                .resolve_by_name_or_id("openrouter/stealth/ox-alpha high")
                .as_ref(),
            Some(&id)
        );
        assert_eq!(
            state
                .resolve_by_name_or_id("openrouter::stealth/ox-alpha high")
                .as_ref(),
            Some(&id)
        );
    }

    #[test]
    fn resolve_by_name_or_id_rejects_ambiguous_bare_id() {
        let mut state = ModelState::default();
        let a = acp::ModelId::new(Arc::from("anthropic::claude-haiku-4-5"));
        let b = acp::ModelId::new(Arc::from("openrouter::claude-haiku-4-5"));
        state.available.insert(
            a.clone(),
            acp::ModelInfo::new(a.clone(), "Claude Haiku 4.5".to_string()),
        );
        state.available.insert(
            b.clone(),
            acp::ModelInfo::new(b.clone(), "Claude Haiku 4.5".to_string()),
        );

        assert!(state.resolve_by_name_or_id("claude-haiku-4-5").is_none());
        assert!(
            state.resolve_by_name_or_id("Claude Haiku 4.5").is_none(),
            "duplicate display names must not resolve ambiguously"
        );
        assert_eq!(
            state
                .resolve_by_name_or_id("openrouter/claude-haiku-4-5")
                .map(|id| id.0.to_string())
                .as_deref(),
            Some("openrouter::claude-haiku-4-5")
        );
    }

    fn state_with_meta(meta: Option<serde_json::Value>) -> ModelState {
        let id = acp::ModelId::new(Arc::from("m"));
        let mut state = ModelState::default();
        state.available.insert(
            id.clone(),
            acp::ModelInfo::new(id.clone(), "M".to_string())
                .meta(meta.and_then(|v| v.as_object().cloned())),
        );
        state.current = Some(id);
        state
    }
}
