//! Optional hints in leading line comments: `// @workflow-input id! integer Slice number`.
//! A trailing ! marks a required key. No source evaluation or implicit defaults.
//!
//! A workflow with no hints is read for the inputs its code names: the fields of its exported
//! `...Input` type and every `input.name` it reads. One is required when its type says so, or
//! when the code throws after testing it for nothing.

use super::workflow_config::{JsonInput, WorkflowInputKey, WorkflowInputKind};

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

/// What a run can be given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Inputs {
    /// Inputs with a field of their own.
    pub fields: Vec<WorkflowInputKey>,
    /// Inputs whose values are lists, objects or of no known type; they are typed into the JSON.
    pub in_json: Vec<JsonInput>,
    /// True when the file has no hints and the names were read from its code.
    pub from_code: bool,
}

/// The inputs of a workflow: its hints when it has any, else what its code reads.
pub(crate) fn read(source: &str) -> Inputs {
    let fields = keys(source);
    if !fields.is_empty() {
        return Inputs { fields, in_json: Vec::new(), from_code: false };
    }
    let code = without_comments(source);
    let mut found = input_type_fields(&code);
    for name in input_reads(&code) {
        if !found.iter().any(|field| field.name == name) {
            found.push(Found { name, optional: true, shape: None });
        }
    }
    let mut inputs =
        Inputs { fields: Vec::new(), in_json: Vec::new(), from_code: !found.is_empty() };
    for field in found {
        let required = !field.optional || throws_when_missing(&code, &field.name);
        let kind = match field.shape.as_deref() {
            Some("string") => Some(WorkflowInputKind::Text),
            Some("boolean") => Some(WorkflowInputKind::Boolean),
            _ => None,
        };
        match kind {
            Some(kind) => {
                let mut key = WorkflowInputKey::new(field.name, kind);
                if required {
                    key = key.require();
                }
                inputs.fields.push(key);
            }
            None => inputs.in_json.push(JsonInput {
                key: field.name,
                required,
                shape: field.shape,
            }),
        }
    }
    inputs
}

/// An input named by the code.
struct Found {
    name: String,
    optional: bool,
    /// Its type as written, when a type declares it.
    shape: Option<String>,
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

fn is_key(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The identifier `text` starts with.
fn ident_at(text: &str) -> &str {
    let end = text.find(|c| !is_ident(c)).unwrap_or(text.len());
    &text[..end]
}

/// Where `word` stands as a whole word in `text`.
fn words(text: &str, word: &str) -> Vec<usize> {
    text.match_indices(word)
        .map(|(at, _)| at)
        .filter(|&at| {
            let before = text[..at].chars().next_back();
            let after = text[at + word.len()..].chars().next();
            !before.is_some_and(is_ident) && !after.is_some_and(is_ident)
        })
        .collect()
}

/// The source with its comments blanked, line for line.
fn without_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut in_block = false;
    for line in source.lines() {
        let trimmed = line.trim_start();
        if in_block {
            in_block = !trimmed.contains("*/");
        } else if trimmed.starts_with("/*") {
            in_block = !trimmed.contains("*/");
        } else if !trimmed.starts_with("//") {
            out.push_str(line.find(" //").map_or(line, |at| &line[..at]));
        }
        out.push('\n');
    }
    out
}

/// The fields of the first `type XInput = {...}` or `interface XInput {...}`.
fn input_type_fields(code: &str) -> Vec<Found> {
    for keyword in ["type", "interface"] {
        for at in words(code, keyword) {
            let rest = code[at + keyword.len()..].trim_start();
            let name = ident_at(rest);
            if !name.ends_with("Input") {
                continue;
            }
            let after = &rest[name.len()..];
            let Some(open) = after.find('{') else {
                continue;
            };
            if after[..open].contains(';') {
                continue;
            }
            if let Some(body) = braces(&after[open..]) {
                return members(body);
            }
        }
    }
    Vec::new()
}

/// What is between the `{` that `text` starts with and the `}` that closes it.
fn braces(text: &str) -> Option<&str> {
    let mut depth = 0usize;
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(&text[1..at]);
                }
            }
            _ => {}
        }
    }
    None
}

/// `name?: type` members of a type body, split where a member ends outside any bracket.
fn members(body: &str) -> Vec<Found> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    let mut prev = ' ';
    for (at, c) in body.char_indices() {
        match c {
            '{' | '[' | '(' | '<' => depth += 1,
            '}' | ']' | ')' => depth = depth.saturating_sub(1),
            '>' if prev != '=' => depth = depth.saturating_sub(1),
            ';' | ',' | '\n' if depth == 0 => {
                parts.push(&body[start..at]);
                start = at + 1;
            }
            _ => {}
        }
        prev = c;
    }
    parts.push(&body[start..]);
    let mut found = Vec::<Found>::new();
    for part in parts {
        let part = part.trim();
        let part = part.strip_prefix("readonly ").unwrap_or(part).trim_start();
        let name = ident_at(part);
        let rest = part[name.len()..].trim_start();
        let (optional, rest) = match rest.strip_prefix('?') {
            Some(rest) => (true, rest.trim_start()),
            None => (false, rest),
        };
        let Some(shape) = rest.strip_prefix(':') else {
            continue;
        };
        if !is_key(name) || found.iter().any(|field| field.name == name) {
            continue;
        }
        let shape = shape.trim();
        found.push(Found {
            name: name.to_string(),
            optional,
            shape: (!shape.is_empty()).then(|| shape.to_string()),
        });
    }
    found
}

/// Names read as `input.name`, `input?.name` or `const { name } = input`, in order.
fn input_reads(code: &str) -> Vec<String> {
    let mut names = Vec::<String>::new();
    let mut add = |name: &str| {
        if is_key(name) && !names.iter().any(|known| known.as_str() == name) {
            names.push(name.to_string());
        }
    };
    for at in words(code, "input") {
        let rest = &code[at + "input".len()..];
        if let Some(rest) = rest.strip_prefix("?.").or_else(|| rest.strip_prefix('.')) {
            let name = ident_at(rest);
            // `input.trim()` calls a method; it reads no key.
            if !rest[name.len()..].starts_with('(') {
                add(name);
            }
        }
        let Some(before) = code[..at].trim_end().strip_suffix('=') else {
            continue;
        };
        let Some(before) = before.trim_end().strip_suffix('}') else {
            continue;
        };
        let Some(open) = before.rfind('{') else {
            continue;
        };
        for part in before[open + 1..].split(',') {
            let part = part.trim();
            if !part.starts_with("...") {
                add(ident_at(part));
            }
        }
    }
    names
}

/// What follows a name in a test that it is empty, with the spaces taken out.
const EMPTY_TESTS: [&str; 10] = [
    ".length===0",
    ".length==0",
    ".length<1",
    "===undefined",
    "==undefined",
    "===null",
    "==null",
    "===\"\"",
    "==\"\"",
    "===''",
];

/// Whether the code throws after testing `name` for nothing: `if (!name) throw ...`.
fn throws_when_missing(code: &str, name: &str) -> bool {
    let lines: Vec<&str> = code.lines().collect();
    for (row, line) in lines.iter().enumerate() {
        let Some(&at) = words(line, "throw").first() else {
            continue;
        };
        let before = &line[..at];
        // `throw` on a row of its own: the test is on the row above.
        let test = if before.contains('(') {
            before
        } else {
            lines[..row].iter().rev().copied().find(|above| !above.trim().is_empty()).unwrap_or("")
        };
        if tests_for_nothing(test, name) {
            return true;
        }
    }
    false
}

fn tests_for_nothing(test: &str, name: &str) -> bool {
    words(test, name).into_iter().any(|at| {
        let before = test[..at].trim_end();
        let before = before
            .strip_suffix("input?.")
            .or_else(|| before.strip_suffix("input."))
            .unwrap_or(before)
            .trim_end();
        if before.ends_with('!') || before.ends_with("typeof") || before.ends_with("isArray(") {
            return true;
        }
        let after: String =
            test[at + name.len()..].chars().filter(|c| !c.is_whitespace()).collect();
        let after = after
            .strip_prefix("?.trim()")
            .or_else(|| after.strip_prefix(".trim()"))
            .unwrap_or(&after);
        EMPTY_TESTS.iter().any(|empty| after.starts_with(empty))
    })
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

    const SLICE: &str = concat!(
        "import { agent, defineWorkflow } from \"pi-workflows\";\n",
        "// What a slice is given.\n",
        "export type SliceInput = {\n",
        "  task?: string; // what to do\n",
        "  files?: string[];\n",
        "  dryRun?: boolean;\n",
        "  needs?: { id: string; why: string }[];\n",
        "};\n",
        "function config(input: SliceInput) {\n",
        "  const task = input.task?.trim();\n",
        "  if (!task) {\n",
        "    throw new Error(\"task\");\n",
        "  }\n",
        "  if (!input.files || input.files.length === 0) throw new Error(\"files\");\n",
        "  return { task, extra: input.label };\n",
        "}\n",
    );

    #[test]
    fn a_workflow_with_no_hints_is_read_for_the_inputs_its_code_names() {
        let inputs = read(SLICE);
        assert_eq!(
            inputs,
            Inputs {
                fields: vec![
                    WorkflowInputKey::new("task", WorkflowInputKind::Text).require(),
                    WorkflowInputKey::new("dryRun", WorkflowInputKind::Boolean),
                ],
                in_json: vec![
                    JsonInput {
                        key: "files".to_string(),
                        required: true,
                        shape: Some("string[]".to_string()),
                    },
                    JsonInput {
                        key: "needs".to_string(),
                        required: false,
                        shape: Some("{ id: string; why: string }[]".to_string()),
                    },
                    JsonInput { key: "label".to_string(), required: false, shape: None },
                ],
                from_code: true,
            }
        );

        // A workflow that reads no input has none, and hints are taken over the code.
        let none = read("export default defineWorkflow({ name: \"a\" });");
        assert!(none.fields.is_empty() && none.in_json.is_empty() && !none.from_code);
        let hinted = read("// @workflow-input brief text\nconst other = input.other;");
        assert_eq!(hinted.fields, vec![WorkflowInputKey::new("brief", WorkflowInputKind::Text)]);
        assert!(hinted.in_json.is_empty() && !hinted.from_code);
    }

    #[test]
    fn enter_does_not_launch_until_what_the_code_needs_is_set() {
        let inputs = read(SLICE);
        let editor = WorkflowConfigEditor::new("slice", inputs.fields)
            .read_from_code(inputs.in_json);
        let mut empty = editor.clone();
        assert_eq!(press(&mut empty, KeyCode::Enter), WorkflowConfigOutcome::Changed);
        let mut no_files = editor.clone().with_initial_input(json!({"task": "x"}));
        assert_eq!(press(&mut no_files, KeyCode::Enter), WorkflowConfigOutcome::Changed);
        let input = json!({"task": "x", "files": ["a.rs"]});
        let mut set = editor.with_initial_input(input.clone());
        assert_eq!(press(&mut set, KeyCode::Enter), WorkflowConfigOutcome::Approved(input));

        // Nothing is marked required, and still an empty input is not a go.
        let inputs = read("const p = ({ input }) => `Do ${input.note}`;");
        assert!(inputs.from_code);
        let editor = WorkflowConfigEditor::new("note", inputs.fields)
            .read_from_code(inputs.in_json);
        let mut empty = editor.clone();
        assert_eq!(press(&mut empty, KeyCode::Enter), WorkflowConfigOutcome::Changed);
        let input = json!({"note": "x"});
        let mut set = editor.with_initial_input(input.clone());
        assert_eq!(press(&mut set, KeyCode::Enter), WorkflowConfigOutcome::Approved(input));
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
