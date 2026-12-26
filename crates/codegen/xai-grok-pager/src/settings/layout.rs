//! Sidebar-section taxonomy shared by the settings panels.
//!
//! The registry ([`crate::settings::registry`]) owns *what* a setting is; this
//! module owns *where the panel draws it*. Each [`SettingCategory`] is one tab,
//! and within a tab the rows are grouped into ordered sections rendered as the
//! left sidebar.
//!
//! Section membership lives here rather than on `SettingMeta` so the upstream
//! registry stays untouched. [`section_for`] is total: unknown keys fall back
//! to [`OTHER_SECTION`], and the panel's `every_setting_has_a_section` test
//! fails the build if a registered key ever lands there.

use crate::settings::{SettingCategory, SettingKey};

/// Fallback section for keys with no declared placement. A registry key
/// reaching this is a bug caught by the panel's `every_setting_has_a_section`
/// test.
pub const OTHER_SECTION: &str = "Other";

/// Ordered sidebar sections for a tab. Order here is the render order;
/// sections with no visible rows are skipped at build time.
pub fn sections_for(category: SettingCategory) -> &'static [&'static str] {
    match category {
        SettingCategory::Appearance => &[
            "Tool calls",
            "Theme",
            "Display",
            "Thinking",
            "Tool output",
            "Prompt",
        ],
        SettingCategory::Popups => &["Tool details"],
        SettingCategory::Mouse => &["Scrolling", "Selection"],
        SettingCategory::Editor => &["Input", "Voice"],
        SettingCategory::Agent => &[
            "Approval",
            "Built-in tools",
            "Pi features",
            super::claude::SECTION,
            "Sessions",
            "Review",
        ],
        SettingCategory::Privacy => &["Data sharing"],
        SettingCategory::Models => &["Defaults", "Recap", "Side questions"],
        SettingCategory::Session => &["Sessions"],
        SettingCategory::Advanced => &["Updates", "Contextual hints", "Diffs"],
    }
}

/// The sidebar section a setting belongs to, within its category's tab.
pub fn section_for(key: SettingKey) -> &'static str {
    if super::claude::is_claude_key(key) {
        return super::claude::SECTION;
    }
    if let Some(spec) = xai_grok_shell::host_features::feature_spec_by_setting_key(key) {
        return spec.section;
    }
    match key {
        // -- Appearance ------------------------------------------------------
        "tool_call_density" => "Tool calls",
        "theme" | "auto_dark_theme" | "auto_light_theme" | "glass" => "Theme",
        "compact_mode"
        | "screen_mode"
        | "show_timestamps"
        | "show_timeline"
        | "transcript_navigation"
        | "page_flip_on_send"
        | "progress_bar"
        | "remote_tui_footer"
        | "display_refresh_auto_cadence"
        | "render_mermaid" => "Display",
        "show_status_tool_calls" => "Tool output",
        "show_thinking_blocks"
        | "collapse_thinking_blocks"
        | "thinking_stream_mode"
        | "thinking_border_colors"
        | "max_thoughts_width" => "Thinking",
        "codemode_expanded_by_default"
        | "side_by_side_edit"
        | "side_by_side_word_highlight"
        | "ctrl_o_tool_expansion"
        | "pi_bash_run_display"
        | "pi_bash_command_format"
        | "show_other_tool_args"
        | "respect_manual_folds" => "Tool output",
        "prompt_cursor" | "simple_mode" | "vim_mode" => "Prompt",
        "dashboard_preview" => "Display",

        // -- Popups ----------------------------------------------------------
        "write_edit_hover_popups" => "Tool details",

        // -- Mouse -----------------------------------------------------------
        "scroll_speed" | "scroll_mode" | "scroll_lines" | "invert_scroll" => "Scrolling",
        "keep_text_selection" | "tool_card_click_action" => "Selection",
        "timeline_haptics" => "Scrolling",

        // -- Editor ----------------------------------------------------------
        "combine_queued_prompts"
        | "cancel_turn_key"
        | "follow_up_behavior"
        | "confirm_before_rewind"
        | "multiline_mode"
        | "prompt_suggestions"
        | "pi_at_search_hidden" => "Input",
        "voice_keybind_enabled" | "voice_capture_mode" | "voice_stt_language" => "Voice",

        // -- Agent -----------------------------------------------------------
        "permission_mode"
        | "remember_tool_approvals"
        | "default_selected_permission"
        | "plan_mode" => "Approval",
        "pi_builtin_tools"
        | "pi_builtin_tools.read"
        | "pi_builtin_tools.bash"
        | "pi_builtin_tools.powershell"
        | "pi_builtin_tools.edit"
        | "pi_builtin_tools.write"
        | "pi_builtin_tools.grep"
        | "pi_builtin_tools.find"
        | "pi_builtin_tools.ls"
        | "pi_builtin_tools.eval"
        | "pi_builtin_tools.codemode" => "Built-in tools",
        "pi_bash"
        | "pi_omp_shell"
        | "pi_eval"
        | "pi_eval_v2_language"
        | "pi_eval_v2_display_mode"
        | "pi_eval_v2_only"
        | "pi_eval_mcp"
        | "pi_cache_graph"
        | "pi_config_skill"
        | "pi_config"
        | "pi_user_markdown"
        | "pi_keep_multi_agent"
        | "pi_custom_tool_renderer"
        | "pi_ask_user_question_notifications"
        | "toolset.ask_user_question.timeout_enabled"
        | "toolset.ask_user_question.timeout_secs" => "Pi features",
        "psm_resume_index"
        | "pi_tree_file_rollback"
        | "pi_tree_skip_summary_prompt"
        | "session_recap"
        | "recap_mermaid" => "Sessions",
        "review_file_tree" | "review_include_reads" => "Review",

        // -- Privacy ---------------------------------------------------------
        "coding_data_sharing" => "Data sharing",

        // -- Models ----------------------------------------------------------
        "default_model" | "fork_secondary_model" | "subagent_model_inheritance" => "Defaults",
        "recap_models" | "recap_model" | "recap_model_2" | "recap_model_3" => "Recap",
        "btw_models" | "btw_model" | "btw_model_2" | "btw_model_3" | "traces_ask_model" => {
            "Side questions"
        }

        // -- Advanced --------------------------------------------------------
        "auto_update" | "show_tips" | "skip_welcome" => "Updates",
        "contextual_hints"
        | "contextual_hints.undo"
        | "contextual_hints.plan_mode"
        | "contextual_hints.image_input"
        | "contextual_hints.send_now"
        | "contextual_hints.small_screen"
        | "contextual_hints.word_select"
        | "contextual_hints.export_copy"
        | "contextual_hints.ssh_wrap" => "Contextual hints",
        "hunk_tracker_mode" => "Diffs",

        _ => OTHER_SECTION,
    }
}
