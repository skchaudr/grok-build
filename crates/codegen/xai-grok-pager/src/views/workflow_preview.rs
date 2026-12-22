//! Prelaunch workflow preview: a readable summary of a `defineWorkflow({...})` definition, read from TypeScript source text.
//!
//! The source is scanned, never evaluated. Only literal values are reported as facts; anything built in code (spreads, helper calls, computed fields) is listed as unresolved instead of guessed.

use std::collections::HashMap;

use crate::render::line_utils::truncate_str;

const MAX_SOURCE_BYTES: usize = 512 * 1024;
const MAX_NESTING: usize = 48;
const NODE_KINDS: [&str; 5] = ["agent", "compute", "notify", "action", "checkpoint"];
const FOOTER: &str = "Read from source text only; prompts and step code were not run.";

/// Renders a compact preview of the workflow defined in `source`, at most `width` columns wide.
pub fn preview(source: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut out = Out {
        lines: Vec::new(),
        width,
    };
    let mut notes: Vec<String> = Vec::new();

    let mut end = source.len().min(MAX_SOURCE_BYTES);
    while !source.is_char_boundary(end) {
        end -= 1;
    }
    if end < source.len() {
        notes.push("source is large; only the first part was read".to_string());
    }
    let src = &source[..end];
    let b = src.as_bytes();

    let calls = find_definitions(src);
    let chosen = calls
        .iter()
        .find(|(at, _)| src[..*at].trim_end().ends_with("export default"))
        .or(calls.first());
    let Some(&(at, open)) = chosen else {
        out.push(0, "Workflow preview unavailable");
        out.push(
            2,
            "No defineWorkflow(…) call in this source. If this file re-exports a workflow, preview the file it points to.",
        );
        out.push(0, FOOTER);
        return out.lines;
    };
    if calls.len() > 1 {
        notes.push(format!(
            "{} other defineWorkflow calls in this file are not shown",
            calls.len() - 1
        ));
    }

    let close = match match_close(b, open, 0) {
        Some(close) => close,
        None => {
            notes.push("definition is not closed; source may be cut off".to_string());
            b.len()
        }
    };
    let args = &src[open + 1..close];
    let first = split_top(args).into_iter().next().unwrap_or("");
    let Some(body) = object_body(first) else {
        out.push(0, "Workflow (definition built in code)");
        out.push(
            2,
            &format!(
                "defineWorkflow({}) is not a readable object literal, so its steps cannot be listed without running it.",
                snippet(first, 48)
            ),
        );
        out.push(0, FOOTER);
        return out.lines;
    };

    let o = Obj::new(body);
    let top_spreads = o.spreads();
    if !top_spreads.is_empty() {
        notes.push(format!(
            "definition inherits {}; fields from there are not shown",
            top_spreads.join(", ")
        ));
    }

    match o.text("name") {
        Field::Static(name) => out.push(0, &format!("Workflow {name}")),
        Field::Dynamic(expr) => {
            out.push(0, "Workflow (computed name)");
            notes.push(format!("name is computed: {expr}"));
        }
        Field::Absent => out.push(0, "Workflow (no name found)"),
    }
    match o.text("title") {
        Field::Static(title) => out.push(0, &format!("Title: {title}")),
        Field::Dynamic(expr) => out.push(0, &format!("Title: computed — {expr}")),
        Field::Absent => {}
    }

    let line_start = src[..at].rfind('\n').map_or(0, |n| n + 1);
    match trailing_comment(&src[..line_start]).or_else(|| leading_comment(src)) {
        Some(doc) => out.push(0, &format!("Purpose (source comment): {doc}")),
        None => out.push(0, "Purpose: not stated in source"),
    }

    let start = match o.text("startAt") {
        Field::Static(id) => {
            out.push(0, &format!("Start: {id}"));
            Some(id)
        }
        Field::Dynamic(expr) => {
            out.push(0, "Start: computed");
            notes.push(format!("start step is computed: {expr}"));
            None
        }
        Field::Absent => {
            out.push(0, "Start: not found");
            None
        }
    };

    let mut input = match o.get("input") {
        Some(parser) => format!("Input: checked by {}", snippet(parser, 40)),
        None if top_spreads.is_empty() => "Input: no parser declared".to_string(),
        None => "Input: parser unresolved".to_string(),
    };
    let fields = input_fields(body);
    if fields.is_empty() {
        input.push_str("; fields not readable statically");
    } else {
        input.push_str(&format!("; source reads input.{}", fields.join(", input.")));
    }
    out.push(0, &input);

    if o.get("settings").is_some() {
        out.push(0, "Settings: declared, can change during a run");
    }
    if let Some(limit) = o.get("maxSteps") {
        out.push(0, &format!("Step limit: {}", snippet(limit, 24)));
    }

    let mut steps: Vec<Step> = Vec::new();
    match o.get("nodes").map(|v| (v, object_body(v))) {
        Some((_, Some(nodes))) => {
            for p in Obj::new(nodes).props {
                if p.spread {
                    notes.push(format!(
                        "steps inherited from …{} are not shown",
                        snippet(p.value, 24)
                    ));
                } else if p.computed {
                    notes.push(format!("step with computed id {} is not shown", p.key));
                } else {
                    steps.push(parse_step(p.key, p.value));
                }
            }
        }
        Some((v, None)) => notes.push(format!("nodes are built in code: {}", snippet(v, 40))),
        None => notes.push("no nodes field found".to_string()),
    }

    if let Some(v) = o.get("includes") {
        match object_body(v) {
            Some(includes) => {
                for p in Obj::new(includes).props {
                    if p.spread || p.computed {
                        notes.push("some includes are computed and not shown".to_string());
                        continue;
                    }
                    let mut step = Step {
                        id: p.key,
                        kind: Some("include".to_string()),
                        ..Default::default()
                    };
                    match object_body(p.value).map(Obj::new) {
                        Some(include) => match include.get("workflow") {
                            Some(child) => step.facts.push(match string_lit(child) {
                                Some(name) => {
                                    format!(
                                        "runs workflow \"{name}\" (resolved by name at run time)"
                                    )
                                }
                                None => format!("runs workflow {}", snippet(child, 32)),
                            }),
                            None => step.unresolved.push("child workflow not found".to_string()),
                        },
                        None => step
                            .unresolved
                            .push(format!("built by {}", snippet(p.value, 40))),
                    }
                    steps.push(step);
                }
            }
            None => notes.push(format!("includes are built in code: {}", snippet(v, 40))),
        }
    }

    let mut edges: Vec<Edge> = Vec::new();
    let mut edges_static = true;
    let mut unread = 0usize;
    match o.get("edges").map(|v| (v, literal_body(v, b'['))) {
        Some((_, Some(list))) => {
            for item in split_top(list) {
                match parse_edge_item(item) {
                    Some(edge) => edges.push(edge),
                    None => unread += 1,
                }
            }
        }
        Some((v, None)) => {
            edges_static = false;
            notes.push(format!("edges are built in code: {}", snippet(v, 40)));
        }
        None => {
            edges_static = false;
            notes.push("no edges field found".to_string());
        }
    }
    if unread > 0 {
        edges_static = false;
        notes.push(format!(
            "{unread} edge entries could not be read statically"
        ));
    }

    let index: HashMap<&str, usize> = steps
        .iter()
        .enumerate()
        .map(|(n, s)| (s.id.as_str(), n))
        .collect();
    let find = |id: &str| index.get(id).copied();
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); steps.len()];
    let mut orphans: Vec<&str> = Vec::new();
    for (n, edge) in edges.iter().enumerate() {
        let owner =
            find(&edge.from).or_else(|| edge.from.split_once('.').and_then(|(key, _)| find(key)));
        match owner {
            Some(step) => outgoing[step].push(n),
            None => orphans.push(edge.from.as_str()),
        }
    }
    if !orphans.is_empty() {
        let shown: Vec<String> = orphans.iter().take(3).map(|id| snippet(id, 24)).collect();
        notes.push(format!(
            "{} edges leave steps that are not shown: {}",
            orphans.len(),
            shown.join(", ")
        ));
    }

    // Walk order: from the start along readable edges, then everything else as declared.
    let mut order: Vec<usize> = Vec::with_capacity(steps.len());
    let mut seen = vec![false; steps.len()];
    if let Some(id) = start.as_deref() {
        match find(id) {
            Some(n) => {
                seen[n] = true;
                order.push(n);
            }
            None => notes.push(format!(
                "start step {} is not among the readable steps",
                snippet(id, 24)
            )),
        }
    }
    let mut next = 0;
    while next < order.len() {
        let current = order[next];
        next += 1;
        for &e in &outgoing[current] {
            for target in &edges[e].targets {
                if let Some(n) = find(target) {
                    if !seen[n] {
                        seen[n] = true;
                        order.push(n);
                    }
                }
            }
        }
    }
    for n in 0..steps.len() {
        if !seen[n] {
            order.push(n);
        }
    }

    out.blank();
    if steps.is_empty() {
        out.push(0, "Steps: none readable");
    } else {
        out.push(0, &format!("Steps ({})", steps.len()));
    }
    for &n in &order {
        let step = &steps[n];
        let mut head = format!(
            "{} · {}",
            step.id,
            step.kind.as_deref().unwrap_or("kind unresolved")
        );
        if let Some(label) = &step.label {
            head.push_str(" · ");
            head.push_str(label);
        }
        if start.as_deref() == Some(step.id.as_str()) {
            out.push(0, &format!("▶ {head}"));
        } else {
            out.push(2, &head);
        }
        if !step.facts.is_empty() {
            out.push(4, &step.facts.join(" · "));
        }
        for unresolved in &step.unresolved {
            out.push(4, &format!("? {unresolved}"));
        }
        for &e in &outgoing[n] {
            let edge = &edges[e];
            let exit = edge
                .from
                .strip_prefix(step.id.as_str())
                .and_then(|rest| rest.strip_prefix('.'));
            match exit {
                Some(exit) => out.push(4, &format!("exit {exit} {}", edge.text)),
                None => out.push(4, &edge.text),
            }
        }
        if outgoing[n].is_empty() && edges_static {
            out.push(4, "■ no outgoing edge");
        }
    }

    let partial = !notes.is_empty() || steps.iter().any(|s| !s.unresolved.is_empty());
    let gates: Vec<&Step> = order
        .iter()
        .map(|&n| &steps[n])
        .filter(|s| s.gate.is_some())
        .collect();
    out.blank();
    if gates.is_empty() {
        out.push(
            0,
            if partial {
                "Gates: none in the readable steps"
            } else {
                "Gates: none"
            },
        );
    } else {
        out.push(0, &format!("Gates ({})", gates.len()));
        for gate in gates {
            let mut line = format!("◆ {} · {}", gate.id, gate.gate.unwrap_or_default());
            if let Some(label) = &gate.label {
                line.push_str(" · ");
                line.push_str(label);
            }
            out.push(2, &line);
        }
    }

    if let Some(v) = o.get("exits") {
        match object_body(v) {
            Some(exits) => {
                let keys: Vec<String> = Obj::new(exits)
                    .props
                    .iter()
                    .map(|p| {
                        if p.spread {
                            "…".to_string()
                        } else {
                            p.key.clone()
                        }
                    })
                    .collect();
                if keys.is_empty() {
                    out.push(0, "Exits: none");
                } else {
                    out.push(0, &format!("Exits: {}", keys.join(", ")));
                }
            }
            None => out.push(0, "Exits: built in code"),
        }
    }

    if steps.iter().any(|s| !s.unresolved.is_empty()) {
        notes.push(
            "steps marked ? take fields from code that was not run; shown values may be overridden"
                .to_string(),
        );
    }
    if !notes.is_empty() {
        out.blank();
        out.push(0, "Not resolved");
        for note in &notes {
            out.push(2, &format!("• {note}"));
        }
    }
    out.blank();
    out.push(0, FOOTER);
    out.lines
}

/// Line sink that sanitizes, word-wraps and width-clamps everything it is given.
struct Out {
    lines: Vec<String>,
    width: usize,
}

impl Out {
    fn blank(&mut self) {
        if self.lines.last().is_some_and(|l| !l.is_empty()) {
            self.lines.push(String::new());
        }
    }

    fn emit(&mut self, indent: usize, text: &str) {
        let line = format!("{}{}", " ".repeat(indent), text);
        self.lines.push(truncate_str(&line, self.width));
    }

    fn push(&mut self, indent: usize, text: &str) {
        let indent = indent.min(self.width / 4);
        let room = self.width.saturating_sub(indent).max(1);
        let hang = if room > 12 { 2 } else { 0 };
        let text = clean(text);
        let mut current = String::new();
        let mut len = 0usize;
        let mut pad = indent;
        let mut limit = room;
        for word in text.split(' ') {
            let w = word.chars().count();
            if len > 0 && len + 1 + w > limit {
                self.emit(pad, &current);
                current.clear();
                len = 0;
                pad = indent + hang;
                limit = room - hang;
            }
            if len > 0 {
                current.push(' ');
                len += 1;
            }
            current.push_str(word);
            len += w;
        }
        if len > 0 {
            self.emit(pad, &current);
        }
    }
}

#[derive(Default)]
struct Step {
    id: String,
    kind: Option<String>,
    label: Option<String>,
    facts: Vec<String>,
    unresolved: Vec<String>,
    gate: Option<&'static str>,
}

struct Edge {
    from: String,
    text: String,
    targets: Vec<String>,
}

enum Field {
    Absent,
    Static(String),
    Dynamic(String),
}

pub(crate) struct Prop<'a> {
    pub(crate) key: String,
    pub(crate) value: &'a str,
    pub(crate) spread: bool,
    pub(crate) computed: bool,
}

/// The properties of one object literal body (the text between its braces).
pub(crate) struct Obj<'a> {
    pub(crate) props: Vec<Prop<'a>>,
}

impl<'a> Obj<'a> {
    pub(crate) fn new(body: &'a str) -> Self {
        Self {
            props: split_top(body).into_iter().map(prop).collect(),
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&'a str> {
        self.props
            .iter()
            .rev()
            .find(|p| !p.spread && !p.computed && p.key == key)
            .map(|p| p.value)
    }

    fn spreads(&self) -> Vec<String> {
        self.props
            .iter()
            .filter(|p| p.spread)
            .map(|p| format!("…{}", snippet(p.value, 24)))
            .collect()
    }

    fn text(&self, key: &str) -> Field {
        match self.get(key) {
            None => Field::Absent,
            Some(v) => match string_lit(v) {
                Some(s) => Field::Static(s),
                None => Field::Dynamic(snippet(v, 48)),
            },
        }
    }
}

fn parse_step(id: String, expr: &str) -> Step {
    let mut step = Step {
        id,
        ..Default::default()
    };
    let mut body = object_body(expr);
    let mut human = false;
    if body.is_none() {
        match call_parts(expr) {
            // PIW's operator gate: a checkpoint built by its own helper.
            Some((callee, args)) if callee == "humanDecision" => {
                body = split_top(args).first().copied().and_then(object_body);
                step.kind = Some("checkpoint".to_string());
                human = true;
            }
            Some((callee, args)) if NODE_KINDS.contains(&callee.as_str()) => {
                body = split_top(args).first().copied().and_then(object_body);
                if body.is_none() {
                    step.unresolved
                        .push(format!("built from {}", snippet(args, 40)));
                }
                step.kind = Some(callee);
            }
            _ => step
                .unresolved
                .push(format!("built by {}", snippet(expr, 48))),
        }
    }
    let Some(body) = body else {
        return step;
    };

    let o = Obj::new(body);
    let spreads = o.spreads();
    let open = !spreads.is_empty();
    if let Field::Static(kind) = o.text("nodeType") {
        step.kind = Some(kind);
    }
    let kind = step.kind.clone().unwrap_or_default();
    for key in ["statusDetail", "summary"] {
        if step.label.is_none() {
            if let Field::Static(text) = o.text(key) {
                step.label = Some(snippet(&text, 60));
            }
        }
    }

    if kind == "agent" || o.get("agent").is_some() {
        step.facts.push(match o.text("agent") {
            Field::Static(agent) => format!("agent {agent}"),
            Field::Dynamic(expr) => format!("agent computed ({expr})"),
            Field::Absent if open => "agent unresolved".to_string(),
            Field::Absent => "agent Pi (the run's own)".to_string(),
        });
        let model = match o.text("model") {
            Field::Static(model) => Some(format!("model {model}")),
            Field::Dynamic(expr) => Some(format!("model computed ({expr})")),
            Field::Absent if open => Some("model unresolved".to_string()),
            Field::Absent => o.get("agent").map(|_| "model not set".to_string()),
        };
        step.facts.extend(model);
    }
    if let Some(remote) = o.get("remote") {
        step.facts
            .push(format!("remote over ssh ({})", snippet(remote, 28)));
    }
    if let Some(tools) = o.get("allowedTools") {
        step.facts.push(match literal_body(tools, b'[') {
            Some(items) => {
                let items = split_top(items);
                let names: Vec<String> = items.iter().filter_map(|i| string_lit(i)).collect();
                if names.len() != items.len() {
                    "tools partly computed".to_string()
                } else if names.is_empty() {
                    "tools none".to_string()
                } else {
                    let shown = names.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
                    if names.len() > 4 {
                        format!("tools {shown} +{}", names.len() - 4)
                    } else {
                        format!("tools {shown}")
                    }
                }
            }
            None => "tools computed".to_string(),
        });
    }
    if let Some(max) = o.get("maxToolCalls") {
        step.facts
            .push(format!("at most {} tool calls", snippet(max, 16)));
    }
    match o.text("expectedOutput") {
        Field::Static(shape) => step.facts.push(format!("expects {}", snippet(&shape, 48))),
        Field::Dynamic(expr) if expr.contains("assistantMessage") => {
            step.facts
                .push("output is the assistant message".to_string());
        }
        _ => {}
    }
    if o.get("validate").is_some() {
        step.facts.push("output validated".to_string());
    }
    if let Some(effect) = o.get("effect") {
        step.facts.push(format!("effect {}", snippet(effect, 36)));
    }
    if o.get("settingsRoute").is_some() {
        step.facts.push("settings route".to_string());
    }
    if kind == "notify" {
        match o.text("kind") {
            Field::Static(k) => step.facts.push(format!("{k} message")),
            Field::Dynamic(_) => step.facts.push("message kind computed".to_string()),
            Field::Absent => {}
        }
    }
    if let Some(timeout) = o.get("timeoutMs") {
        step.facts.push(timeout_label(timeout));
    }
    if kind == "checkpoint" {
        step.gate = Some(if human || o.get("humanDecision").is_some() {
            "verified human decision"
        } else {
            "waits for input"
        });
    }
    if open {
        step.unresolved.push(format!(
            "inherits {} (not resolved; may add or override fields)",
            spreads.join(", ")
        ));
    }
    step
}

/// An entry of the `edges` array: an edge literal, or PIW's `humanDecisionEdge({from, cases})`.
fn parse_edge_item(item: &str) -> Option<Edge> {
    if let Some(body) = object_body(item) {
        return parse_edge(&Obj::new(body));
    }
    let (callee, args) = call_parts(item)?;
    if callee != "humanDecisionEdge" {
        return None;
    }
    let e = Obj::new(object_body(split_top(args).first()?)?);
    let Field::Static(from) = e.text("from") else {
        return None;
    };
    if !e.spreads().is_empty() {
        return None;
    }
    let cases = Obj::new(object_body(e.get("cases")?)?);
    let mut targets = Vec::new();
    let mut parts = Vec::new();
    for case in &cases.props {
        match string_lit(case.value) {
            Some(target) if !case.spread => {
                parts.push(format!("{} → {target}", case.key));
                targets.push(target);
            }
            _ => parts.push(format!("{} → ?", case.key)),
        }
    }
    Some(Edge {
        from,
        text: format!("→ on choice: {}", parts.join(", ")),
        targets,
    })
}

fn parse_edge(e: &Obj<'_>) -> Option<Edge> {
    let Field::Static(from) = e.text("from") else {
        return None;
    };
    if e.props.iter().any(|p| p.spread) {
        return None;
    }
    if let Some(switch) = e.get("switch") {
        let switch = Obj::new(object_body(switch)?);
        let on = match switch.text("on") {
            Field::Static(path) => path,
            Field::Dynamic(expr) => format!("({expr})"),
            Field::Absent => "?".to_string(),
        };
        let cases = Obj::new(object_body(switch.get("cases")?)?);
        let mut targets = Vec::new();
        let mut parts = Vec::new();
        for case in &cases.props {
            if case.spread {
                parts.push("… → ?".to_string());
                continue;
            }
            match string_lit(case.value) {
                Some(target) => {
                    parts.push(format!("{} → {target}", case.key));
                    targets.push(target);
                }
                None => parts.push(format!("{} → ?", case.key)),
            }
        }
        return Some(Edge {
            from,
            text: format!("→ on {on}: {}", parts.join(", ")),
            targets,
        });
    }
    match e.text("to") {
        Field::Static(to) => Some(Edge {
            from,
            text: format!("→ {to}"),
            targets: vec![to],
        }),
        _ => None,
    }
}

fn timeout_label(expr: &str) -> String {
    let expr = strip_trivia(expr);
    if expr == "null" {
        return "no timeout".to_string();
    }
    let mut ms: Option<u64> = Some(1);
    for part in expr.split('*') {
        let digits: String = part.trim().chars().filter(|c| *c != '_').collect();
        ms = match (ms, digits.parse::<u64>()) {
            (Some(a), Ok(b)) => a.checked_mul(b),
            _ => None,
        };
    }
    match ms {
        Some(ms) if ms >= 60_000 && ms % 60_000 == 0 => format!("timeout {}m", ms / 60_000),
        Some(ms) if ms >= 1000 && ms % 1000 == 0 => format!("timeout {}s", ms / 1000),
        Some(ms) => format!("timeout {ms}ms"),
        None => "timeout computed".to_string(),
    }
}

/// Names read as `input.<field>` inside the definition; a hint, not a schema.
fn input_fields(body: &str) -> Vec<String> {
    let b = body.as_bytes();
    let mut found: Vec<String> = Vec::new();
    for (i, _) in body.match_indices("input.") {
        if i > 0 && is_ident(b[i - 1]) {
            continue;
        }
        let start = i + "input.".len();
        let end = ident_end(b, start);
        if end > start {
            let name = &body[start..end];
            if !found.iter().any(|f| f == name) {
                found.push(name.to_string());
            }
        }
        if found.len() >= 6 {
            break;
        }
    }
    found
}

/// The comment that ends right before the workflow statement, if any.
fn trailing_comment(before: &str) -> Option<String> {
    let text = before.trim_end();
    if text.ends_with("*/") {
        let start = text.rfind("/*")?;
        return comment_text(text[start..].lines());
    }
    let mut lines: Vec<&str> = text
        .lines()
        .rev()
        .take_while(|l| l.trim_start().starts_with("//"))
        .collect();
    lines.reverse();
    comment_text(lines.into_iter())
}

/// The comment that opens the file, if any.
fn leading_comment(src: &str) -> Option<String> {
    let mut text = src.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with("#!") {
        text = match text.find('\n') {
            Some(n) => text[n..].trim_start(),
            None => "",
        };
    }
    if text.starts_with("/*") {
        let end = text.find("*/")?;
        return comment_text(text[..end + 2].lines());
    }
    comment_text(
        text.lines()
            .take_while(|l| l.trim_start().starts_with("//")),
    )
}

fn comment_text<'a>(lines: impl Iterator<Item = &'a str>) -> Option<String> {
    const SKIP: [&str; 8] = [
        "@",
        "eslint",
        "prettier",
        "biome",
        "istanbul",
        "Copyright",
        "SPDX",
        "#",
    ];
    let mut parts: Vec<&str> = Vec::new();
    for line in lines {
        let line = line
            .trim()
            .trim_start_matches('/')
            .trim_start_matches('*')
            .trim_end_matches('/')
            .trim_end_matches('*')
            .trim();
        if line.is_empty() || SKIP.iter().any(|p| line.starts_with(p)) {
            continue;
        }
        parts.push(line);
    }
    if parts.is_empty() {
        None
    } else {
        Some(snippet(&parts.join(" "), 200))
    }
}

/// Drops control and invisible direction characters and collapses whitespace, so source text cannot disturb the terminal.
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        {
            continue;
        }
        if c.is_whitespace() || c.is_control() {
            space = !out.is_empty();
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    out
}

fn snippet(s: &str, max: usize) -> String {
    let cleaned = clean(s);
    if cleaned.chars().count() <= max {
        return cleaned;
    }
    let mut cut: String = cleaned.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

// ---------------------------------------------------------------------------
// Source scanning
// ---------------------------------------------------------------------------

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80
}

fn ident_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && is_ident(b[i]) {
        i += 1;
    }
    i
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn skip_string(b: &[u8], start: usize) -> usize {
    let quote = b[start];
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'\n' => return i,
            c if c == quote => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

fn skip_template(b: &[u8], start: usize, nesting: usize) -> usize {
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'`' => return i + 1,
            b'$' if b.get(i + 1).copied() == Some(b'{') => {
                if nesting >= MAX_NESTING {
                    return b.len();
                }
                match match_close(b, i + 1, nesting + 1) {
                    Some(end) => i = end + 1,
                    None => return b.len(),
                }
            }
            _ => i += 1,
        }
    }
    b.len()
}

fn skip_regex(b: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    let mut class = false;
    while i < b.len() {
        match b[i] {
            b'\n' => return None,
            b'\\' => i += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => {
                i += 1;
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1;
                }
                return Some(i);
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn is_comment(b: &[u8], i: usize) -> bool {
    b[i] == b'/' && matches!(b.get(i + 1).copied(), Some(b'/' | b'*'))
}

/// End of the string, template, comment or regex literal starting at `i`, if one starts there.
fn skip_atom(b: &[u8], i: usize, prev: u8, nesting: usize) -> Option<usize> {
    match b[i] {
        b'"' | b'\'' => Some(skip_string(b, i)),
        b'`' => Some(skip_template(b, i, nesting)),
        b'/' => match b.get(i + 1).copied() {
            Some(b'/') => Some(
                b[i..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(b.len(), |n| i + n),
            ),
            Some(b'*') => Some(
                b[i + 2..]
                    .windows(2)
                    .position(|w| w == b"*/")
                    .map_or(b.len(), |n| i + 2 + n + 2),
            ),
            _ if matches!(
                prev,
                0 | b'('
                    | b','
                    | b'='
                    | b':'
                    | b'['
                    | b'!'
                    | b'&'
                    | b'|'
                    | b'?'
                    | b'{'
                    | b';'
                    | b'>'
            ) =>
            {
                skip_regex(b, i)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Yields code bytes with their index, skipping strings, templates, comments and regex literals.
struct Code<'a> {
    b: &'a [u8],
    i: usize,
    prev: u8,
    nesting: usize,
}

impl<'a> Code<'a> {
    fn new(b: &'a [u8], start: usize, nesting: usize) -> Self {
        Self {
            b,
            i: start,
            prev: 0,
            nesting,
        }
    }
}

impl Iterator for Code<'_> {
    type Item = (usize, u8);

    fn next(&mut self) -> Option<(usize, u8)> {
        while self.i < self.b.len() {
            let i = self.i;
            if let Some(end) = skip_atom(self.b, i, self.prev, self.nesting) {
                if !is_comment(self.b, i) {
                    self.prev = b'"';
                }
                self.i = end.max(i + 1);
                continue;
            }
            let c = self.b[i];
            self.i += 1;
            if !c.is_ascii_whitespace() {
                self.prev = c;
            }
            return Some((i, c));
        }
        None
    }
}

/// Index of the bracket that closes the one at `open`.
pub(crate) fn match_close(b: &[u8], open: usize, nesting: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in Code::new(b, open, nesting) {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Splits on top-level commas, dropping empty segments and surrounding comments.
pub(crate) fn split_top(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (i, c) in Code::new(s.as_bytes(), 0, 0) {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
        .into_iter()
        .map(strip_trivia)
        .filter(|p| !p.is_empty())
        .collect()
}

pub(crate) fn strip_trivia(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        if s.starts_with("//") {
            s = match s.find('\n') {
                Some(n) => &s[n..],
                None => "",
            };
        } else if s.starts_with("/*") {
            s = match s.find("*/") {
                Some(n) => &s[n + 2..],
                None => "",
            };
        } else {
            return s.trim_end();
        }
    }
}

fn prop(seg: &str) -> Prop<'_> {
    if let Some(rest) = seg.strip_prefix("...") {
        return Prop {
            key: String::new(),
            value: rest.trim(),
            spread: true,
            computed: false,
        };
    }
    let b = seg.as_bytes();
    let (mut key, after, computed) = match b.first().copied() {
        Some(b'"' | b'\'') => {
            let end = skip_string(b, 0).min(b.len());
            (unquote(&seg[..end]), end, false)
        }
        Some(b'[') => {
            let end = match_close(b, 0, 0).map_or(b.len(), |e| e + 1);
            (snippet(&seg[..end], 24), end, true)
        }
        _ => {
            let end = ident_end(b, 0);
            (seg[..end].to_string(), end, end == 0)
        }
    };
    let rest = strip_trivia(&seg[after..]);
    let value = if let Some(v) = rest.strip_prefix(':') {
        strip_trivia(v)
    } else if rest.is_empty() {
        &seg[..after]
    } else {
        // Method shorthand (`run() {}`, `async run() {}`): the value is code.
        if key == "async" {
            let end = ident_end(rest.as_bytes(), 0);
            if end > 0 {
                key = rest[..end].to_string();
            }
        }
        seg
    };
    Prop {
        key,
        value,
        spread: false,
        computed,
    }
}

fn unquote(lit: &str) -> String {
    let mut chars = lit.chars();
    let quote = chars.next();
    let mut inner = chars.as_str();
    if let Some(q) = quote {
        inner = inner.strip_suffix(q).unwrap_or(inner);
    }
    let mut out = String::with_capacity(inner.len());
    let mut it = inner.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n' | 't' | 'r') => out.push(' '),
            Some(escaped) => out.push(escaped),
            None => {}
        }
    }
    out
}

/// The value of `v` when it is a plain string literal (no interpolation), else `None`.
pub(crate) fn string_lit(v: &str) -> Option<String> {
    let v = strip_trivia(v);
    let b = v.as_bytes();
    let end = match b.first().copied()? {
        b'"' | b'\'' => skip_string(b, 0).min(b.len()),
        b'`' => {
            let end = skip_template(b, 0, 0).min(b.len());
            if v[..end].contains("${") {
                return None;
            }
            end
        }
        _ => return None,
    };
    if end < 2 || b[end - 1] != b[0] {
        return None;
    }
    let rest = strip_trivia(&v[end..]);
    if rest.is_empty() || rest.starts_with("as ") || rest.starts_with("satisfies ") {
        Some(unquote(&v[..end]))
    } else {
        None
    }
}

pub(crate) fn literal_body(expr: &str, open: u8) -> Option<&str> {
    let expr = strip_trivia(expr);
    let b = expr.as_bytes();
    if b.first().copied() != Some(open) {
        return None;
    }
    let close = match_close(b, 0, 0)?;
    Some(&expr[1..close])
}

pub(crate) fn object_body(expr: &str) -> Option<&str> {
    literal_body(expr, b'{')
}

fn skip_generics(b: &[u8], start: usize) -> usize {
    if b.get(start).copied() != Some(b'<') {
        return start;
    }
    let mut depth = 0usize;
    for (n, &c) in b[start..].iter().enumerate().take(4096) {
        match c {
            b'<' => depth += 1,
            b'>' if n > 0 && b[start + n - 1] == b'=' => {}
            b'>' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return start + n + 1;
                }
            }
            b';' => break,
            _ => {}
        }
    }
    start
}

/// Splits `callee(args)` into the callee's last path segment and the argument text.
fn call_parts(expr: &str) -> Option<(String, &str)> {
    let expr = strip_trivia(expr);
    let expr = match expr.strip_prefix("await ") {
        Some(rest) => rest.trim_start(),
        None => expr,
    };
    let b = expr.as_bytes();
    let mut i = 0;
    while i < b.len() && (is_ident(b[i]) || b[i] == b'.') {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let callee = expr[..i].rsplit('.').next().unwrap_or_default().to_string();
    let open = skip_ws(b, skip_generics(b, skip_ws(b, i)));
    if b.get(open).copied() != Some(b'(') {
        return None;
    }
    let close = match_close(b, open, 0)?;
    Some((callee, &expr[open + 1..close]))
}

/// Every `defineWorkflow(` call in code position, as (identifier index, open paren index).
pub(crate) fn find_definitions(src: &str) -> Vec<(usize, usize)> {
    const NAME: &[u8] = b"defineWorkflow";
    let b = src.as_bytes();
    let mut found = Vec::new();
    for (i, c) in Code::new(b, 0, 0) {
        if c != b'd' || !b[i..].starts_with(NAME) {
            continue;
        }
        if i > 0 && is_ident(b[i - 1]) {
            continue;
        }
        let after = i + NAME.len();
        if b.get(after).copied().is_some_and(is_ident) {
            continue;
        }
        if src[..i].trim_end().ends_with("function") {
            continue;
        }
        let open = skip_ws(b, skip_generics(b, skip_ws(b, after)));
        if b.get(open).copied() == Some(b'(') {
            found.push((i, open));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::preview;

    #[test]
    fn human_decision_gate_and_its_branches_are_listed() {
        let source = r#"
            export default defineWorkflow({
              name: "gated",
              startAt: "ask",
              nodes: {
                ask: humanDecision({ audience: "operator", choices, request: () => q() }),
                ship: compute({ run: () => 1 }),
                halt: compute({ run: () => 0 }),
              },
              edges: [
                humanDecisionEdge({
                  from: "ask",
                  choices,
                  cases: { approve: "ship", cancel: "halt" },
                }),
              ],
            });
        "#;
        let text = preview(source, 120).join("\n");
        assert!(text.contains("verified human decision"), "{text}");
        assert!(text.contains("approve → ship"), "{text}");
        assert!(text.contains("cancel → halt"), "{text}");
        assert!(!text.contains("built by humanDecision"), "{text}");
        assert!(!text.contains("could not be read statically"), "{text}");
    }
}
