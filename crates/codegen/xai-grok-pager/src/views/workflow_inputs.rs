//! Optional hints in leading line comments: `// @workflow-input id! integer Slice number`.
//! A trailing ! marks a required key. No source evaluation or implicit defaults.

use super::workflow_config::{WorkflowInputKey, WorkflowInputKind};

pub(crate) fn keys(source: &str) -> Vec<WorkflowInputKey> {
    let mut fields = Vec::<WorkflowInputKey>::new();
    for line in source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let Some(comment) = line.strip_prefix("//") else {
            break;
        };
        let Some(hint) = comment.trim_start().strip_prefix("@workflow-input ") else {
            continue;
        };
        let mut words = hint.split_whitespace();
        let Some(raw) = words.next() else { continue };
        let key = raw.strip_suffix('!').unwrap_or(raw);
        if key.is_empty()
            || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || fields.iter().any(|field| field.key == key)
        {
            continue;
        }
        let kind = match words.next() {
            Some("text") => WorkflowInputKind::Text,
            Some("identifier") => WorkflowInputKind::Identifier,
            Some("tools") => WorkflowInputKind::ToolList,
            Some("bool") => WorkflowInputKind::Boolean,
            Some("integer") => WorkflowInputKind::Integer,
            _ => continue,
        };
        let mut field = WorkflowInputKey::new(key, kind);
        if key != raw {
            field = field.require();
        }
        let description = words.collect::<Vec<_>>().join(" ");
        if !description.is_empty() {
            field = field.describe(description);
        }
        fields.push(field);
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::super::workflow_config::{WorkflowConfigEditor, WorkflowConfigOutcome};
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use serde_json::json;

    fn press(editor: &mut WorkflowConfigEditor, code: KeyCode) -> WorkflowConfigOutcome {
        editor.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn only_leading_known_hints_are_fields() {
        let source = "// @workflow-input brief text Describe the task\n\
                      // @workflow-input brief bool\n\
                      // @workflow-input extra mystery\n\
                      const s = `\n// @workflow-input agent identifier\n`;";
        assert_eq!(
            keys(source),
            vec![
                WorkflowInputKey::new("brief", WorkflowInputKind::Text)
                    .describe("Describe the task")
            ]
        );
        assert!(keys("export default {}").is_empty());
    }

    #[test]
    fn field_edits_preserve_scalar_types_and_other_json_until_launch() {
        let mut editor = WorkflowConfigEditor::new(
            "test",
            keys("// @workflow-input demo bool\n// @workflow-input id! integer"),
        )
        .with_initial_input(json!({"other": {"a": 1}}));
        assert_eq!(
            press(&mut editor, KeyCode::Enter),
            WorkflowConfigOutcome::Changed
        );
        press(&mut editor, KeyCode::Char(' '));
        editor.paste("true");
        press(&mut editor, KeyCode::Enter);
        press(&mut editor, KeyCode::Down);
        press(&mut editor, KeyCode::Tab);
        editor.paste("5.1");
        press(&mut editor, KeyCode::Enter);
        assert!(!editor.input().contains_key("id"));
        press(&mut editor, KeyCode::Esc);
        press(&mut editor, KeyCode::Tab);
        editor.paste("5");
        press(&mut editor, KeyCode::Enter);
        assert_eq!(
            press(&mut editor, KeyCode::Enter),
            WorkflowConfigOutcome::Approved(json!({"demo": true, "id": 5, "other": {"a": 1}}))
        );
    }
}
