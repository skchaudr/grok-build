//! Workflow source model for the bench: reads a `.workflow.ts` file's steps and settings, and writes one change in place.
//!
//! The source is scanned with the same scanner as the preview and never evaluated. Every edit replaces, inserts or deletes whole byte ranges of the original text, so comments, order and spacing elsewhere stay as they were.

use std::collections::HashMap;

use super::workflow_preview::{
    Obj, find_definitions, literal_body, match_close, object_body, split_top, string_lit,
    strip_trivia,
};

const MAX_SOURCE_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    Agent,
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Model,
    Session,
    Tools,
    CallLimit,
    Prompt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    /// The key is absent.
    Unset,
    /// Decoded text; a prompt that is one plain string or template.
    Literal(String),
    /// The expression's source text, when code computes the value.
    Code(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub id: String,
    pub kind: StepKind,
    /// The step runs in Claude (`agent: "claude"`), whose tool names are capitalised.
    pub claude: bool,
    pub model: SettingValue,
    pub session: SettingValue,
    /// None: key absent, or not a plain list of strings.
    pub tools: Option<Vec<String>>,
    pub call_limit: SettingValue,
    pub prompt: SettingValue,
}

struct NodeRef<'a> {
    id: String,
    value: &'a str,
    body: Option<&'a str>,
    kind: StepKind,
    callee: String,
}

impl<'a> NodeRef<'a> {
    fn body(&self) -> Result<&'a str, String> {
        self.body.ok_or_else(|| {
            format!(
                "step {} is built in code; its settings cannot be edited here",
                self.id
            )
        })
    }
}

struct EdgeRef<'a> {
    text: &'a str,
    from: Option<String>,
    /// The target and the slice holding its string literal, for `{ from, to }` edges.
    plain_to: Option<(String, &'a str)>,
    targets: Vec<String>,
}

impl EdgeRef<'_> {
    fn is_plain(&self) -> bool {
        self.plain_to.is_some() && self.from.is_some()
    }

    fn from_id(&self) -> &str {
        self.from.as_deref().unwrap_or("")
    }

    fn to_id(&self) -> &str {
        self.plain_to.as_ref().map_or("", |t| t.0.as_str())
    }
}

struct Parsed<'a> {
    root: Obj<'a>,
    root_body: &'a str,
    consts: HashMap<String, String>,
    nodes: Vec<NodeRef<'a>>,
    nodes_body: Option<&'a str>,
    edges_value: Option<&'a str>,
    edges_body: Option<&'a str>,
    edges: Option<Vec<EdgeRef<'a>>>,
}

struct Edit {
    start: usize,
    end: usize,
    text: String,
}

fn ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$'
}

fn off(source: &str, slice: &str) -> usize {
    slice.as_ptr() as usize - source.as_ptr() as usize
}

fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn decode(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut it = inner.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\n') | None => {}
            Some(other) => out.push(other),
        }
    }
    out
}

/// The decoded text of `v` when it is one plain string or template with no interpolation.
fn plain_lit(v: &str) -> Option<String> {
    string_lit(v)?;
    let v = strip_trivia(v);
    let b = v.as_bytes();
    let q = *b.first()?;
    let mut i = 1;
    while i < b.len() && b[i] != q {
        if b[i] == b'\\' {
            i += 1;
        }
        i += 1;
    }
    Some(decode(v.get(1..i.min(b.len()))?))
}

/// What an arrow function returns: the `x` of `() => x` or `(ctx) => x`.
fn arrow_body(v: &str) -> Option<&str> {
    let v = strip_trivia(v);
    if !v.starts_with('(') {
        return None;
    }
    let close = close_of(v.as_bytes(), 0)?;
    let rest = v[close + 1..].trim_start().strip_prefix("=>")?;
    Some(rest.trim_start())
}

/// The index after the string, template or comment that starts at `i`; None when code starts there.
fn skip_quiet(b: &[u8], i: usize) -> Option<usize> {
    match b[i] {
        q @ (b'"' | b'\'') => {
            let mut j = i + 1;
            while j < b.len() && b[j] != q && b[j] != b'\n' {
                if b[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            Some((j + 1).min(b.len()))
        }
        b'`' => {
            let mut j = i + 1;
            while j < b.len() && b[j] != b'`' {
                if b[j] == b'\\' {
                    j += 2;
                } else if b[j] == b'$' && b.get(j + 1) == Some(&b'{') {
                    j = close_of(b, j + 1).map_or(b.len(), |close| close + 1);
                } else {
                    j += 1;
                }
            }
            Some((j + 1).min(b.len()))
        }
        b'/' if b.get(i + 1) == Some(&b'/') => {
            Some(b[i..].iter().position(|c| *c == b'\n').map_or(b.len(), |n| i + n))
        }
        b'/' if b.get(i + 1) == Some(&b'*') => {
            let mut j = i + 2;
            while j + 1 < b.len() && !(b[j] == b'*' && b[j + 1] == b'/') {
                j += 1;
            }
            Some((j + 2).min(b.len()))
        }
        _ => None,
    }
}

/// The index of the bracket that closes the one at `open`. Brackets in strings, templates and
/// comments do not count.
fn close_of(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < b.len() {
        if let Some(next) = skip_quiet(b, i) {
            i = next;
            continue;
        }
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$'
}

/// The function a prompt's code hands the work to: the `name` of `name(..)` or `(ctx) => name(..)`.
fn called_name(expr: &str) -> Option<&str> {
    let body = arrow_body(expr).unwrap_or_else(|| strip_trivia(expr)).trim();
    let end = body.bytes().position(|c| !is_ident(c))?;
    let (name, rest) = body.split_at(end);
    if name.is_empty() || name.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let rest = rest.trim_start();
    if !rest.starts_with('(') {
        return None;
    }
    (close_of(rest.as_bytes(), 0)? + 1 == rest.len()).then_some(name)
}

/// The bytes of `function name(..) {..}` in the file, from `function` to its closing brace.
fn function_range(source: &str, name: &str) -> Option<(usize, usize)> {
    let b = source.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if let Some(next) = skip_quiet(b, i) {
            i = next;
            continue;
        }
        if b[i..].starts_with(b"function") && (i == 0 || !is_ident(b[i - 1])) {
            let gap = i + "function".len();
            let mut j = gap;
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            let after = j + name.len();
            if j > gap
                && b[j..].starts_with(name.as_bytes())
                && !b.get(after).is_some_and(|c| is_ident(*c))
            {
                let mut params = after;
                while params < b.len() && b[params] != b'(' {
                    params += 1;
                }
                let mut open = close_of(b, params)? + 1;
                while open < b.len() && b[open] != b'{' {
                    open = skip_quiet(b, open).unwrap_or(open + 1);
                }
                let close = close_of(b, open)?;
                return Some((i, close + 1));
            }
        }
        i += 1;
    }
    None
}

/// The function in this file that a code prompt calls, and its whole declaration. That is where
/// the words of such a prompt are, so it is what the bench opens for editing.
pub fn prompt_function(source: &str, expr: &str) -> Option<(String, String)> {
    let name = called_name(expr)?;
    let (start, end) = function_range(source, name)?;
    Some((name.to_string(), source[start..end].to_string()))
}

/// An edit of code is kept only when the file still reads with the steps it had.
fn same_steps(before: &str, after: &str) -> Result<(), String> {
    let ids = |text: &str| {
        read_steps(text).map(|steps| steps.into_iter().map(|s| s.id).collect::<Vec<_>>())
    };
    match (ids(before), ids(after)) {
        (Ok(a), Ok(b)) if a == b => Ok(()),
        _ => Err("not saved: with this code the steps of the file can no longer be read".to_string()),
    }
}

/// Replace the declaration of function `name` with `text`, as code.
pub fn set_function(source: &str, name: &str, text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(format!("not saved: function {name} would be empty"));
    }
    let (start, end) = function_range(source, name)
        .ok_or_else(|| format!("function {name} is no longer in the file"))?;
    let out = apply(source, vec![Edit { start, end, text: text.to_string() }])?;
    same_steps(source, &out)?;
    Ok(out)
}

/// Replace the code that builds a step's prompt with `code`, written as code and not as a string.
pub fn set_prompt_code(source: &str, step: &str, code: &str) -> Result<String, String> {
    let code = code.trim();
    if code.is_empty() {
        return Err("not saved: the prompt would have no code".to_string());
    }
    let p = parse(source)?;
    let node = p.node(step)?;
    let body = node.body()?;
    let o = Obj::new(body);
    let cur = o.get("prompt").ok_or_else(|| format!("{step} has no prompt"))?;
    let vo = off(source, cur);
    let mut text = code.to_string();
    // A comment at the end must not swallow the comma that follows the value.
    if code.lines().last().is_some_and(|line| line.contains("//")) {
        text.push('\n');
    }
    if !keyed(source, vo) {
        text = format!("prompt: {text}");
    }
    let out = apply(source, vec![Edit { start: vo, end: vo + cur.len(), text }])?;
    same_steps(source, &out)?;
    Ok(out)
}

/// Add a step as `add_step` does, with its prompt as a function: pi-workflows refuses a prompt
/// that is a bare string.
pub fn add_agent_step(source: &str, after: Option<&str>, id: &str) -> Result<String, String> {
    let text = add_step(source, after, id)?;
    let prompt = read_steps(&text)?.into_iter().find(|s| s.id == id).map(|s| s.prompt);
    match prompt {
        Some(SettingValue::Literal(words)) => {
            set_setting(&text, id, Setting::Prompt, &words, false)
        }
        _ => Ok(text),
    }
}

fn prompt_lit(v: &str) -> Option<String> {
    plain_lit(v).or_else(|| arrow_body(v).and_then(plain_lit))
}

fn is_count(v: &str) -> bool {
    let v = v.trim();
    v.bytes().any(|c| c.is_ascii_digit()) && v.bytes().all(|c| c.is_ascii_digit() || c == b'_')
}

fn plain_list(v: &str) -> Option<Vec<String>> {
    let items = split_top(literal_body(v, b'[')?);
    let names: Vec<String> = items.iter().filter_map(|i| plain_lit(i)).collect();
    (names.len() == items.len()).then_some(names)
}

fn call_args(expr: &str) -> Option<(&str, &str)> {
    let expr = strip_trivia(expr);
    let b = expr.as_bytes();
    let mut i = 0;
    while i < b.len() && (ident_byte(b[i]) || b[i] == b'.') {
        i += 1;
    }
    if i == 0 || b.get(i).copied() != Some(b'(') {
        return None;
    }
    let close = match_close(b, i, 0)?;
    Some((
        expr[..i].rsplit('.').next().unwrap_or(""),
        &expr[i + 1..close],
    ))
}

/// The index after the `]` that closes the list opening at `open`. Brackets inside strings are
/// passed over.
fn list_end(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            quote @ (b'"' | b'\'' | b'`') => {
                i += 1;
                while i < b.len() && b[i] != quote {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The names `v` stands for: a plain list, a top-level const list (`WORK_TOOLS`), or a list
/// that spreads one (`[...WORK_TOOLS, "Edit"]`).
fn resolve_list(v: &str, lists: &HashMap<String, Vec<String>>) -> Option<Vec<String>> {
    let v = v.trim();
    if !v.is_empty() && v.bytes().all(ident_byte) {
        return lists.get(v).cloned();
    }
    let mut names = Vec::new();
    for item in split_top(literal_body(v, b'[')?).iter() {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        match item.strip_prefix("...") {
            Some(name) => names.extend(lists.get(name.trim())?.iter().cloned()),
            None => names.push(plain_lit(item)?),
        }
    }
    Some(names)
}

/// Top-level `const NAME = [..]` lists of plain strings, on one line or several.
fn top_const_lists(source: &str) -> HashMap<String, Vec<String>> {
    let bytes = source.as_bytes();
    let mut texts: Vec<(String, &str)> = Vec::new();
    for line in source.lines() {
        let rest = line.strip_prefix("export ").unwrap_or(line);
        let Some(rest) = rest.strip_prefix("const ") else {
            continue;
        };
        let Some((name, value)) = rest.split_once('=') else {
            continue;
        };
        // `const NAME: string[] = [..]` names NAME.
        let name = name.split(':').next().unwrap_or("").trim();
        if name.is_empty() || !name.bytes().all(ident_byte) {
            continue;
        }
        let mut start = off(source, value);
        while bytes.get(start).is_some_and(|c| c.is_ascii_whitespace()) {
            start += 1;
        }
        if bytes.get(start) != Some(&b'[') {
            continue;
        }
        let Some(end) = list_end(bytes, start) else {
            continue;
        };
        texts.push((name.to_string(), &source[start..end]));
    }
    let mut found = HashMap::new();
    // Twice, so a list that spreads another one is read too.
    for _ in 0..2 {
        for (name, text) in &texts {
            if found.contains_key(name) {
                continue;
            }
            if let Some(list) = resolve_list(text, &found) {
                found.insert(name.clone(), list);
            }
        }
    }
    found
}

fn top_consts(source: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    for line in source.lines() {
        let rest = line.strip_prefix("export ").unwrap_or(line);
        let Some(rest) = rest.strip_prefix("const ") else {
            continue;
        };
        let Some((name, value)) = rest.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || !name.bytes().all(ident_byte) {
            continue;
        }
        let value = value.trim().trim_end_matches(';').trim_end();
        if let Some(text) = plain_lit(value) {
            found.insert(name.to_string(), text);
        }
    }
    found
}

fn node_ref(id: String, value: &str) -> NodeRef<'_> {
    if let Some(body) = object_body(value) {
        let agent = Obj::new(body).get("nodeType").and_then(string_lit).as_deref() == Some("agent");
        return NodeRef {
            id,
            value,
            body: Some(body),
            kind: if agent { StepKind::Agent } else { StepKind::Code },
            callee: String::new(),
        };
    }
    if let Some((callee, args)) = call_args(value) {
        let body = split_top(args).into_iter().next().and_then(object_body);
        return NodeRef {
            id,
            value,
            body,
            kind: if callee == "agent" {
                StepKind::Agent
            } else {
                StepKind::Code
            },
            callee: callee.to_string(),
        };
    }
    NodeRef {
        id,
        value,
        body: None,
        kind: StepKind::Code,
        callee: String::new(),
    }
}

fn case_targets(o: &Obj<'_>) -> Vec<String> {
    let mut targets = Vec::new();
    if let Some(to) = o.get("to").and_then(string_lit) {
        targets.push(to);
    }
    let cases = o
        .get("switch")
        .and_then(object_body)
        .map(Obj::new)
        .and_then(|s| s.get("cases"))
        .or_else(|| o.get("cases"));
    if let Some(cases) = cases.and_then(object_body) {
        for p in Obj::new(cases).props {
            if !p.spread {
                if let Some(t) = string_lit(p.value) {
                    targets.push(t);
                }
            }
        }
    }
    targets
}

fn edge_ref(item: &str) -> EdgeRef<'_> {
    let direct = object_body(item);
    let body = direct.or_else(|| {
        call_args(item)
            .and_then(|(_, args)| split_top(args).into_iter().next())
            .and_then(object_body)
    });
    let Some(body) = body else {
        return EdgeRef {
            text: item,
            from: None,
            plain_to: None,
            targets: Vec::new(),
        };
    };
    let o = Obj::new(body);
    let plain = direct.is_some() && o.get("switch").is_none() && !o.props.iter().any(|p| p.spread);
    let plain_to = if plain {
        o.get("to")
            .and_then(|t| string_lit(t).map(|s| (s, t)))
    } else {
        None
    };
    EdgeRef {
        text: item,
        from: o.get("from").and_then(string_lit),
        plain_to,
        targets: case_targets(&o),
    }
}

fn parse(source: &str) -> Result<Parsed<'_>, String> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err("the workflow file is too large to edit here".to_string());
    }
    let open = find_definitions(source)
        .first()
        .map(|d| d.1)
        .ok_or("no defineWorkflow({...}) found")?;
    let close =
        match_close(source.as_bytes(), open, 0).ok_or("defineWorkflow( is not closed")?;
    let first = split_top(&source[open + 1..close])
        .into_iter()
        .next()
        .ok_or("defineWorkflow() has no definition")?;
    let root_body = object_body(first).ok_or("the definition is not an object literal")?;
    let root = Obj::new(root_body);
    let nodes_body = root.get("nodes").and_then(object_body);
    let nodes = match nodes_body {
        Some(b) => Obj::new(b)
            .props
            .into_iter()
            .filter(|p| !p.spread && !p.computed)
            .map(|p| node_ref(p.key, p.value))
            .collect(),
        None => Vec::new(),
    };
    let edges_value = root.get("edges");
    let edges_body = edges_value.and_then(|v| literal_body(v, b'['));
    let edges = edges_body.map(|b| split_top(b).into_iter().map(edge_ref).collect());
    Ok(Parsed {
        root,
        root_body,
        consts: top_consts(source),
        nodes,
        nodes_body,
        edges_value,
        edges_body,
        edges,
    })
}

impl<'a> Parsed<'a> {
    fn node(&self, id: &str) -> Result<&NodeRef<'a>, String> {
        self.nodes
            .iter()
            .find(|n| n.id == id)
            .ok_or_else(|| format!("no step named {id}"))
    }

    fn const_of(&self, v: &str) -> Option<&String> {
        let v = v.trim();
        if v.is_empty() || !v.bytes().all(ident_byte) {
            return None;
        }
        self.consts.get(v)
    }

    fn text(&self, v: Option<&str>) -> SettingValue {
        match v {
            None => SettingValue::Unset,
            Some(v) => match plain_lit(v) {
                Some(s) => SettingValue::Literal(s),
                None => match self.const_of(v) {
                    Some(s) => SettingValue::Literal(s.clone()),
                    None => SettingValue::Code(v.trim().to_string()),
                },
            },
        }
    }

    /// Indices into `nodes`: edges followed from startAt (first target first), then the rest in file order.
    fn order(&self) -> Vec<usize> {
        let index: HashMap<&str, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(n, s)| (s.id.as_str(), n))
            .collect();
        let mut seen = vec![false; self.nodes.len()];
        let mut out = Vec::new();
        let mut stack: Vec<String> = self
            .root
            .get("startAt")
            .and_then(string_lit)
            .into_iter()
            .collect();
        while let Some(id) = stack.pop() {
            let Some(&i) = index.get(id.as_str()) else {
                continue;
            };
            if seen[i] {
                continue;
            }
            seen[i] = true;
            out.push(i);
            let mut next: Vec<&str> = Vec::new();
            if let Some(edges) = &self.edges {
                for e in edges.iter().filter(|e| e.from.as_deref() == Some(id.as_str())) {
                    next.extend(e.targets.iter().map(String::as_str));
                }
            }
            for t in next.into_iter().rev() {
                stack.push(t.to_string());
            }
        }
        for (i, done) in seen.iter().enumerate() {
            if !done {
                out.push(i);
            }
        }
        out
    }

    fn step(&self, n: &NodeRef<'a>) -> Step {
        let o = n.body.map(Obj::new);
        let get = |k: &str| o.as_ref().and_then(|o| o.get(k));
        let call_limit = match get("maxToolCalls") {
            None => SettingValue::Unset,
            Some(v) if is_count(v) => {
                SettingValue::Literal(v.trim().chars().filter(|c| *c != '_').collect())
            }
            Some(v) => SettingValue::Code(v.trim().to_string()),
        };
        let prompt = match get("prompt") {
            None => SettingValue::Unset,
            Some(v) => match prompt_lit(v) {
                Some(s) => SettingValue::Literal(s),
                None => SettingValue::Code(v.trim().to_string()),
            },
        };
        Step {
            id: n.id.clone(),
            kind: n.kind,
            claude: get("agent").and_then(string_lit).as_deref() == Some("claude"),
            model: self.text(get("model")),
            session: self.text(get("session")),
            tools: get("allowedTools").and_then(plain_list),
            call_limit,
            prompt,
        }
    }

    /// Why `cur` cannot be rewritten as plain text, when it cannot.
    fn code_reason(&self, setting: Setting, cur: &str) -> Option<String> {
        let (label, ok) = match setting {
            Setting::Model => (
                "the model",
                plain_lit(cur).is_some() || self.const_of(cur).is_some(),
            ),
            Setting::Session => (
                "the session",
                plain_lit(cur).is_some() || self.const_of(cur).is_some(),
            ),
            Setting::CallLimit => ("the call limit", is_count(cur)),
            Setting::Prompt => ("the prompt", prompt_lit(cur).is_some()),
            Setting::Tools => ("the tools", plain_list(cur).is_some()),
        };
        if ok {
            return None;
        }
        let flat = cur.split_whitespace().collect::<Vec<_>>().join(" ");
        let verb = if setting == Setting::Tools { "are" } else { "is" };
        Some(format!(
            "{label} {verb} computed by code and cannot be replaced with a plain value here: {flat}"
        ))
    }
}

fn line_start(source: &str, pos: usize) -> usize {
    source.as_bytes()[..pos]
        .iter()
        .rposition(|&c| c == b'\n')
        .map_or(0, |i| i + 1)
}

fn line_indent(source: &str, pos: usize) -> String {
    source[line_start(source, pos)..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

/// The position after an entry that ends at `end`: past its comma and same-line comment when there is a comma, else `end`.
fn after_entry(source: &str, end: usize) -> (usize, bool) {
    let b = source.as_bytes();
    let skip = |mut i: usize| {
        while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
            i += 1;
        }
        i
    };
    let i = skip(end);
    if b.get(i).copied() != Some(b',') {
        return (end, false);
    }
    let after = i + 1;
    let j = skip(after);
    if source[j..].starts_with("//") {
        let stop = source[j..].find('\n').map_or(b.len(), |n| j + n);
        return (stop, true);
    }
    (after, true)
}

/// The byte range to delete for an entry spanning `start..end`, taking its whole line when it has the line to itself.
fn remove_range(source: &str, start: usize, end: usize) -> (usize, usize) {
    let b = source.as_bytes();
    let (after, _) = after_entry(source, end);
    let ls = line_start(source, start);
    if source[ls..start].chars().all(|c| c == ' ' || c == '\t') {
        let mut e = after;
        while e < b.len() && (b[e] == b' ' || b[e] == b'\t' || b[e] == b'\r') {
            e += 1;
        }
        if b.get(e).copied() == Some(b'\n') {
            return (ls, e + 1);
        }
    }
    (start, after)
}

/// Where the key of the entry whose value starts at `value_off` begins; the value itself for shorthand entries.
fn key_start(source: &str, value_off: usize) -> usize {
    let b = source.as_bytes();
    let mut i = value_off;
    while i > 0 && b[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    if i == 0 || b[i - 1] != b':' {
        return value_off;
    }
    i -= 1;
    while i > 0 && b[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    if i > 0 && (b[i - 1] == b'"' || b[i - 1] == b'\'') {
        let q = b[i - 1];
        let mut j = i - 1;
        while j > 0 {
            j -= 1;
            if b[j] == q {
                return j;
            }
        }
        return i - 1;
    }
    while i > 0 && ident_byte(b[i - 1]) {
        i -= 1;
    }
    i
}

fn keyed(source: &str, value_off: usize) -> bool {
    key_start(source, value_off) != value_off
}

fn apply(source: &str, edits: Vec<Edit>) -> Result<String, String> {
    let mut tagged: Vec<(usize, Edit)> = edits.into_iter().enumerate().collect();
    tagged.sort_by(|a, b| (b.1.start, b.0).cmp(&(a.1.start, a.0)));
    let mut out = source.to_string();
    let mut limit = source.len();
    for (_, e) in tagged {
        if e.start > e.end || e.end > limit {
            return Err("two changes touch the same place; make them one at a time".to_string());
        }
        out.replace_range(e.start..e.end, &e.text);
        limit = e.start;
    }
    Ok(out)
}

/// Adds `make(indent)` as a new entry after the last one of `obj`, whose body text is `body`.
fn insert_key(source: &str, obj: &Obj<'_>, body: &str, make: impl Fn(&str) -> String) -> Edit {
    match obj.props.last() {
        Some(p) => {
            let vo = off(source, p.value);
            let vend = vo + p.value.len();
            let indent = line_indent(source, vo);
            let (pos, comma) = after_entry(source, vend);
            let text = make(&indent);
            if comma {
                Edit {
                    start: pos,
                    end: pos,
                    text: format!("\n{indent}{text},"),
                }
            } else {
                Edit {
                    start: vend,
                    end: vend,
                    text: format!(",\n{indent}{text}"),
                }
            }
        }
        None => fill_empty(source, body, |inner| format!("{},", make(inner))),
    }
}

/// Fills an empty `{}` or `[]` body with one entry on its own line.
fn fill_empty(source: &str, body: &str, make: impl Fn(&str) -> String) -> Edit {
    let b0 = off(source, body);
    let closing = line_indent(source, b0);
    let inner = format!("{closing}  ");
    Edit {
        start: b0,
        end: b0 + body.len(),
        text: format!("\n{inner}{}\n{closing}", make(&inner)),
    }
}

fn mentions(text: &str, id: &str) -> bool {
    ['"', '\'', '`']
        .iter()
        .any(|q| text.contains(&format!("{q}{id}{q}")))
}

fn edge_text(from: &str, to: &str) -> String {
    format!("{{ from: {}, to: {} }}", quote(from), quote(to))
}

fn agent_entry(indent: &str, id: &str, model: &str, session: &str) -> String {
    format!(
        "{id}: agent({{\n{indent}  agent: \"claude\",\n{indent}  model: {},\n{indent}  session: {},\n{indent}  allowedTools: [],\n{indent}  prompt: () => \"Describe what this step should do.\",\n{indent}}}),",
        quote(model),
        quote(session)
    )
}

/// Steps in run order: follow edges from startAt, then the rest in file order.
pub fn read_steps(source: &str) -> Result<Vec<Step>, String> {
    let p = parse(source)?;
    let lists = top_const_lists(source);
    Ok(p
        .order()
        .into_iter()
        .map(|i| {
            let node = &p.nodes[i];
            let mut step = p.step(node);
            // Tools named by a shared list (`allowedTools: WORK_TOOLS`) are that list.
            if step.tools.is_none() {
                step.tools = node
                    .body
                    .and_then(|body| Obj::new(body).get("allowedTools"))
                    .and_then(|v| resolve_list(v, &lists));
            }
            step
        })
        .collect())
}

/// The code a step's tools are computed by, when they are neither a list nor a shared list.
pub fn tools_code(source: &str, step: &str) -> Option<String> {
    let p = parse(source).ok()?;
    let body = p.node(step).ok()?.body?;
    let v = Obj::new(body).get("allowedTools")?.trim();
    resolve_list(v, &top_const_lists(source)).is_none().then(|| v.to_string())
}

/// The shared top-level const a step's value comes from (for example `MODEL`), when it uses one.
pub fn shared_const(source: &str, step: &str, setting: Setting) -> Option<String> {
    let key = setting_key(setting);
    let p = parse(source).ok()?;
    let body = p.node(step).ok()?.body?;
    let v = Obj::new(body).get(key)?.trim();
    if setting == Setting::Tools {
        let named = !v.is_empty()
            && v.bytes().all(ident_byte)
            && top_const_lists(source).contains_key(v);
        return named.then(|| v.to_string());
    }
    p.const_of(v).map(|_| v.to_string())
}

/// Each step's harness: its `agent:` value, as written. A step with no `agent` key is left out.
pub fn harnesses(source: &str) -> HashMap<String, String> {
    let Ok(p) = parse(source) else {
        return HashMap::new();
    };
    p.nodes
        .iter()
        .filter_map(|n| {
            let v = Obj::new(n.body?).get("agent")?;
            Some((n.id.clone(), string_lit(v).unwrap_or_else(|| v.trim().to_string())))
        })
        .collect()
}

/// The text with the workflow's own `name:` changed from `old` to `new`. A name that is not
/// `old`, or that code computes, stays as it is.
pub fn rename_workflow(source: &str, old: &str, new: &str) -> String {
    let Ok(p) = parse(source) else {
        return source.to_string();
    };
    let Some(v) = p.root.get("name") else {
        return source.to_string();
    };
    if string_lit(v).as_deref() != Some(old) {
        return source.to_string();
    }
    let so = off(source, v);
    apply(source, vec![Edit { start: so, end: so + v.len(), text: quote(new) }])
        .unwrap_or_else(|_| source.to_string())
}

/// Set a step's harness: its `agent:` key. `pi`, or nothing, takes the key out, which is how
/// the file says a Pi step. A harness that code computes is refused. Tool names are not
/// respelled here; the caller writes the step's tools into the text this gives back.
pub fn set_harness(source: &str, step: &str, harness: &str) -> Result<String, String> {
    let p = parse(source)?;
    let node = p.node(step)?;
    let body = node.body()?;
    let o = Obj::new(body);
    let name = harness.trim();
    let remove = name.is_empty() || name == "pi";
    match o.get("agent") {
        Some(cur) => {
            if string_lit(cur).is_none() {
                return Err(
                    "code sets this step's harness; change it in the workflow file".to_string()
                );
            }
            let vo = off(source, cur);
            let vend = vo + cur.len();
            if remove {
                let (s, e) = remove_range(source, key_start(source, vo), vend);
                return apply(source, vec![Edit { start: s, end: e, text: String::new() }]);
            }
            apply(source, vec![Edit { start: vo, end: vend, text: quote(name) }])
        }
        None => {
            if remove {
                return Ok(source.to_string());
            }
            let value = quote(name);
            let edit = insert_key(source, &o, body, |_| format!("agent: {value}"));
            apply(source, vec![edit])
        }
    }
}

fn setting_key(setting: Setting) -> &'static str {
    match setting {
        Setting::Model => "model",
        Setting::Session => "session",
        Setting::Tools => "allowedTools",
        Setting::CallLimit => "maxToolCalls",
        Setting::Prompt => "prompt",
    }
}

/// Text for Model, Session, CallLimit and Prompt; an empty value removes an optional key.
/// Refuses a Code value unless `overwrite_code`. Every byte outside the one value stays as it is.
/// A prompt is always written as a function, the only form pi-workflows takes.
/// Changing a model that comes from a shared const writes the literal on this step only.
pub fn set_setting(
    source: &str,
    step: &str,
    setting: Setting,
    value: &str,
    overwrite_code: bool,
) -> Result<String, String> {
    if setting == Setting::Tools {
        return Err("tools are changed with set_tools".to_string());
    }
    let key = setting_key(setting);
    let p = parse(source)?;
    let node = p.node(step)?;
    let body = node.body()?;
    let o = Obj::new(body);
    let trimmed = value.trim();
    let remove = trimmed.is_empty() && setting != Setting::Prompt;
    let new = match setting {
        Setting::CallLimit => {
            if !remove && !trimmed.bytes().all(|c| c.is_ascii_digit()) {
                return Err("the call limit is a whole number".to_string());
            }
            trimmed.to_string()
        }
        Setting::Prompt => quote(value),
        _ => quote(trimmed),
    };
    match o.get(key) {
        Some(cur) => {
            if !overwrite_code {
                if let Some(reason) = p.code_reason(setting, cur) {
                    return Err(reason);
                }
            }
            let vo = off(source, cur);
            let vend = vo + cur.len();
            if remove {
                let (s, e) = remove_range(source, key_start(source, vo), vend);
                return apply(source, vec![Edit { start: s, end: e, text: String::new() }]);
            }
            let mut text = if setting == Setting::Prompt {
                // A plain-text arrow keeps its own head (`() =>`, `(ctx) =>`); a bare string or
                // code becomes `() => "text"`.
                match arrow_body(cur).filter(|body| plain_lit(body).is_some()) {
                    Some(body) => format!("{}{new}", &cur[..off(cur, body)]),
                    None => format!("() => {new}"),
                }
            } else {
                new
            };
            if !keyed(source, vo) {
                text = format!("{key}: {text}");
            }
            apply(source, vec![Edit { start: vo, end: vend, text }])
        }
        None => {
            if remove {
                return Ok(source.to_string());
            }
            let new = if setting == Setting::Prompt { format!("() => {new}") } else { new };
            let edit = insert_key(source, &o, body, |_| format!("{key}: {new}"));
            apply(source, vec![edit])
        }
    }
}

pub fn set_tools(source: &str, step: &str, tools: &[String]) -> Result<String, String> {
    set_tools_over(source, step, tools, false)
}

/// As `set_tools`. Tools that come from a shared list (`WORK_TOOLS`) are written as a list on
/// this step only, and the shared list stays. Tools that code computes are refused unless
/// `overwrite_code`.
pub fn set_tools_over(
    source: &str,
    step: &str,
    tools: &[String],
    overwrite_code: bool,
) -> Result<String, String> {
    let p = parse(source)?;
    let node = p.node(step)?;
    let body = node.body()?;
    let o = Obj::new(body);
    let list = format!(
        "[{}]",
        tools.iter().map(|t| quote(t)).collect::<Vec<_>>().join(", ")
    );
    let edit = match o.get("allowedTools") {
        Some(cur) => {
            let readable = resolve_list(cur, &top_const_lists(source)).is_some();
            if !overwrite_code && !readable {
                if let Some(reason) = p.code_reason(Setting::Tools, cur) {
                    return Err(reason);
                }
            }
            let vo = off(source, cur);
            let text = if keyed(source, vo) {
                list
            } else {
                format!("allowedTools: {list}")
            };
            Edit { start: vo, end: vo + cur.len(), text }
        }
        None => insert_key(source, &o, body, |_| format!("allowedTools: {list}")),
    };
    apply(source, vec![edit])
}

#[cfg(test)]
mod shared_tool_list_tests {
    use super::*;

    const SHARED: &str = r#"const WORK_TOOLS = ["Read", "Grep", "Bash(rg:*)"];
export default defineWorkflow({
  name: "demo",
  startAt: "scout",
  nodes: {
    scout: agent({ agent: "claude", allowedTools: WORK_TOOLS, prompt: () => "Find it." }),
    build: agent({ agent: "claude", allowedTools: [...WORK_TOOLS, "Edit"], prompt: () => "Build it." }),
  },
  edges: [],
});
"#;

    fn tools_of(source: &str, id: &str) -> Option<Vec<String>> {
        let steps = read_steps(source).expect("steps");
        steps.into_iter().find(|step| step.id == id).expect("the step").tools
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn tools_from_a_shared_list_are_read_and_changed_on_one_step() {
        assert_eq!(tools_of(SHARED, "scout"), Some(names(&["Read", "Grep", "Bash(rg:*)"])));
        assert_eq!(
            tools_of(SHARED, "build"),
            Some(names(&["Read", "Grep", "Bash(rg:*)", "Edit"]))
        );
        assert_eq!(
            shared_const(SHARED, "scout", Setting::Tools).as_deref(),
            Some("WORK_TOOLS")
        );
        assert_eq!(tools_code(SHARED, "scout"), None);

        let changed = set_tools(SHARED, "scout", &names(&["Read"])).expect("a shared list is changed");
        assert!(changed.contains("allowedTools: [\"Read\"]"), "{changed}");
        // The shared list and the other step stay as they were.
        assert!(
            changed.contains("const WORK_TOOLS = [\"Read\", \"Grep\", \"Bash(rg:*)\"];"),
            "{changed}"
        );
        assert_eq!(
            tools_of(&changed, "build"),
            Some(names(&["Read", "Grep", "Bash(rg:*)", "Edit"]))
        );
        assert_eq!(shared_const(&changed, "scout", Setting::Tools), None);
    }

    #[test]
    fn tools_computed_by_code_are_named_in_a_whole_sentence_and_replaced_only_when_asked() {
        let source = SHARED.replace("allowedTools: WORK_TOOLS", "allowedTools: pickTools(\"scout\")");
        assert_eq!(tools_of(&source, "scout"), None);
        assert_eq!(tools_code(&source, "scout").as_deref(), Some("pickTools(\"scout\")"));
        let reason = set_tools(&source, "scout", &names(&["Read"])).expect_err("code is kept");
        assert!(reason.starts_with("the tools are computed by code"), "{reason}");
        assert!(reason.ends_with("pickTools(\"scout\")"), "{reason}");
        let changed =
            set_tools_over(&source, "scout", &names(&["Read"]), true).expect("asked to replace");
        assert_eq!(tools_of(&changed, "scout"), Some(names(&["Read"])));
    }
}

/// Inserts an agent step after `after` (None: first) and joins the edges around it.
pub fn add_step(source: &str, after: Option<&str>, id: &str) -> Result<String, String> {
    let valid = id
        .bytes()
        .next()
        .is_some_and(|c| !c.is_ascii_digit())
        && id.bytes().all(ident_byte);
    if !valid {
        return Err("a step name uses letters, digits and _, and does not start with a digit".to_string());
    }
    let p = parse(source)?;
    if p.nodes.iter().any(|n| n.id == id) {
        return Err(format!("a step named {id} already exists"));
    }
    let nodes_body = p
        .nodes_body
        .ok_or("the steps are built in code; a step cannot be added here")?;
    let order = p.order();
    let anchor = match after {
        Some(a) => Some(p.node(a)?),
        None => order.first().map(|&i| &p.nodes[i]),
    };
    let (model, session) = match anchor.and_then(|n| n.body).map(Obj::new) {
        Some(o) => {
            let lit = |k: &str| {
                o.get(k).and_then(|v| plain_lit(v).or_else(|| p.const_of(v).cloned()))
            };
            (lit("model"), lit("session"))
        }
        None => (None, None),
    };
    let model = model.unwrap_or_else(|| "sonnet".to_string());
    let session = session.unwrap_or_else(|| "work".to_string());

    let mut edits: Vec<Edit> = Vec::new();
    match (after, p.nodes.first()) {
        (Some(a), _) => {
            let n = p.node(a)?;
            let vo = off(source, n.value);
            let vend = vo + n.value.len();
            let indent = line_indent(source, vo);
            let entry = agent_entry(&indent, id, &model, &session);
            let (pos, comma) = after_entry(source, vend);
            edits.push(if comma {
                Edit { start: pos, end: pos, text: format!("\n{indent}{entry}") }
            } else {
                Edit { start: vend, end: vend, text: format!(",\n{indent}{entry}") }
            });
        }
        (None, Some(first)) => {
            let ks = key_start(source, off(source, first.value));
            let ls = line_start(source, ks);
            let indent = line_indent(source, ks);
            let entry = agent_entry(&indent, id, &model, &session);
            if source[ls..ks].chars().all(|c| c == ' ' || c == '\t') {
                edits.push(Edit { start: ls, end: ls, text: format!("{indent}{entry}\n") });
            } else {
                edits.push(Edit { start: ks, end: ks, text: format!("{entry}\n{indent}") });
            }
        }
        (None, None) => {
            edits.push(fill_empty(source, nodes_body, |inner| {
                agent_entry(inner, id, &model, &session)
            }));
        }
    }

    let none = Vec::new();
    let edges: &Vec<EdgeRef> = p.edges.as_ref().unwrap_or(&none);
    let mut new_edge: Option<String> = None;
    match after {
        Some(a) => {
            let outs: Vec<&EdgeRef> = edges
                .iter()
                .filter(|e| e.from.as_deref() == Some(a))
                .collect();
            if outs.len() > 1 || outs.iter().any(|e| !e.is_plain()) {
                return Err(format!(
                    "{a} has more than one way out; add the step on one of its branches by hand"
                ));
            }
            match outs.first().and_then(|e| e.plain_to.as_ref()) {
                Some((to, slice)) => {
                    let so = off(source, slice);
                    edits.push(Edit { start: so, end: so + slice.len(), text: quote(id) });
                    new_edge = Some(edge_text(id, to));
                }
                None => new_edge = Some(edge_text(a, id)),
            }
        }
        None => {
            let start = p.root.get("startAt");
            let old = start
                .and_then(string_lit)
                .filter(|s| p.nodes.iter().any(|n| &n.id == s));
            if let Some(old) = old {
                new_edge = Some(edge_text(id, &old));
            }
            match start {
                Some(v) if string_lit(v).is_some() => {
                    let so = off(source, v);
                    edits.push(Edit { start: so, end: so + v.len(), text: quote(id) });
                }
                Some(_) => return Err("startAt is computed by code; it cannot be moved here".to_string()),
                None => edits.push(insert_key(source, &p.root, p.root_body, |_| {
                    format!("startAt: {}", quote(id))
                })),
            }
        }
    }

    if let Some(edge) = new_edge {
        let edit = match (&p.edges, p.edges_body) {
            (Some(list), Some(body)) => match list.last() {
                Some(last) => {
                    let lo = off(source, last.text);
                    let lend = lo + last.text.len();
                    let indent = line_indent(source, lo);
                    let (pos, comma) = after_entry(source, lend);
                    if comma {
                        Edit { start: pos, end: pos, text: format!("\n{indent}{edge},") }
                    } else {
                        Edit { start: lend, end: lend, text: format!(",\n{indent}{edge}") }
                    }
                }
                None => fill_empty(source, body, |_| format!("{edge},")),
            },
            _ if p.edges_value.is_some() => {
                return Err("the edges are built in code; the step cannot be joined here".to_string());
            }
            _ => insert_key(source, &p.root, p.root_body, |ind| {
                format!("edges: [\n{ind}  {edge},\n{ind}]")
            }),
        };
        edits.push(edit);
    }
    apply(source, edits).map(|text| ensure_agent_import(&text))
}

/// The pi-workflows import line must name `agent` for the step just added.
fn ensure_agent_import(text: &str) -> String {
    for (start, line) in line_spans(text) {
        let t = line.trim_start();
        if !t.starts_with("import {") || !t.contains("pi-workflows") {
            continue;
        }
        let (Some(open), Some(close)) = (line.find('{'), line.find('}')) else {
            break;
        };
        let names = &line[open + 1..close];
        if names.split(',').any(|n| n.trim() == "agent") {
            break;
        }
        let rest = names.trim();
        let joined = if rest.is_empty() { "agent".to_string() } else { format!("agent, {rest}") };
        let mut out = String::with_capacity(text.len() + 7);
        out.push_str(&text[..start + open + 1]);
        out.push(' ');
        out.push_str(&joined);
        out.push(' ');
        out.push_str(&text[start + close..]);
        return out;
    }
    text.to_string()
}

fn line_spans(text: &str) -> Vec<(usize, &str)> {
    let mut spans = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        spans.push((at, line.trim_end_matches('\n')));
        at += line.len();
    }
    spans
}

/// Removes the step. Joins its neighbours when it has one way in and one plain way out;
/// refuses with a reason when a switch or an include uses it.
pub fn remove_step(source: &str, id: &str) -> Result<String, String> {
    let p = parse(source)?;
    let node = p.node(id)?;
    let none = Vec::new();
    let edges: &Vec<EdgeRef> = p.edges.as_ref().unwrap_or(&none);
    if edges.iter().any(|e| !e.is_plain() && mentions(e.text, id)) {
        return Err(format!("a switch uses {id}; change the switch first"));
    }
    if p.nodes
        .iter()
        .any(|n| n.id != id && n.callee == "include" && mentions(n.value, id))
    {
        return Err(format!("an include uses {id}; change the include first"));
    }
    let ins: Vec<&EdgeRef> = edges
        .iter()
        .filter(|e| e.is_plain() && e.to_id() == id && e.from_id() != id)
        .collect();
    let outs: Vec<&EdgeRef> = edges
        .iter()
        .filter(|e| e.is_plain() && e.from_id() == id && e.to_id() != id)
        .collect();
    let join = ins.len() == 1 && outs.len() == 1;
    let mut edits: Vec<Edit> = Vec::new();
    for e in edges
        .iter()
        .filter(|e| e.is_plain() && (e.from_id() == id || e.to_id() == id))
    {
        let joined_in = join && std::ptr::eq(ins[0].text, e.text);
        match (&e.plain_to, joined_in) {
            (Some((_, slice)), true) => {
                let so = off(source, slice);
                edits.push(Edit { start: so, end: so + slice.len(), text: quote(outs[0].to_id()) });
            }
            _ => {
                let s = off(source, e.text);
                let (a, b) = remove_range(source, s, s + e.text.len());
                edits.push(Edit { start: a, end: b, text: String::new() });
            }
        }
    }
    if let Some(v) = p.root.get("startAt") {
        if string_lit(v).as_deref() == Some(id) {
            let order = p.order();
            let pos = order.iter().position(|&i| p.nodes[i].id == id);
            let next = outs
                .first()
                .map(|e| e.to_id().to_string())
                .or_else(|| {
                    pos.and_then(|k| order.get(k + 1))
                        .map(|&i| p.nodes[i].id.clone())
                })
                .or_else(|| {
                    order
                        .iter()
                        .map(|&i| &p.nodes[i].id)
                        .find(|n| n.as_str() != id)
                        .cloned()
                })
                .unwrap_or_default();
            let so = off(source, v);
            edits.push(Edit { start: so, end: so + v.len(), text: quote(&next) });
        }
    }
    let vo = off(source, node.value);
    let (s, e) = remove_range(source, key_start(source, vo), vo + node.value.len());
    edits.push(Edit { start: s, end: e, text: String::new() });
    apply(source, edits)
}

/// The starting file for a new workflow: no steps.
pub fn empty_workflow(name: &str) -> String {
    format!(
        "import {{ agent, defineWorkflow }} from \"@osolmaz/pi-workflows\";\n\nexport default defineWorkflow({{\n  name: {},\n  startAt: \"\",\n  nodes: {{}},\n  edges: [],\n}});\n",
        quote(name)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"import { defineWorkflow } from "pi-workflows";

const CRATE = "crates/codegen/xai-grok-pager";
const MODEL = "sonnet";
const MAX_APPLY_FAILURES = 3;

export default defineWorkflow({
  name: "message-viewer-return",
  title: "Tab back into the message viewer where you left it",
  startAt: "scout",
  maxSteps: 80,
  nodes: {
    scout: agent({
      agent: "claude",
      model: MODEL,
      session: "work",
      allowedTools: ["Read", "Bash(ssh sab-air gortex:*)"],
      maxToolCalls: 15,
      timeoutMs: 10 * 60_000,
      prompt: () =>
        [
          `You are the scout. Work in ${CRATE}.`,
          "1. the message viewer",
        ].join("\n"),
    }),

    build: agent({
      agent: "claude",
      model: MODEL,
      session: "work",
      allowedTools: [],
      timeoutMs: 15 * 60_000,
      prompt: () => "Write the diff.",
    }),

    apply: action({
      effect: idempotentEffect("git.apply"),
      timeoutMs: 60_000,
      run: async ({ outputs }) => {
        return { ok: true };
      },
    }),
    integrate: action({ timeoutMs: 1000, run: async () => ({}) }),
    verify: action({ timeoutMs: 45 * 60_000, run: async () => ({}) }),
    review: agent({ agent: "claude", model: "opus", session: "judge", allowedTools: ["Read"], prompt: () => "Review it." }),
    decide: compute({ run: () => ({}) }),
    land: action({ run: async () => ({}) }),
  },
  edges: [
    { from: "scout", to: "build" },
    { from: "build", to: "apply" },
    { from: "apply", to: "integrate" },
    { from: "integrate", to: "verify" },
    { from: "verify", to: "review" },
    { from: "review", to: "decide" },
    { from: "decide", to: "land" },
  ],
});
"#;

    const SWITCHED: &str = r#"export default defineWorkflow({
  name: "s",
  startAt: "a",
  nodes: {
    a: agent({ model: "m", prompt: "p" }),
    b: compute({ run: () => 1 }),
    c: compute({ run: () => 2 }),
  },
  edges: [
    { from: "a", switch: { on: "$.ok", cases: { true: "b", false: "c" } } },
  ],
});
"#;

    fn ids(source: &str) -> Vec<String> {
        read_steps(source).unwrap().into_iter().map(|s| s.id).collect()
    }

    #[test]
    fn steps_are_in_run_order() {
        assert_eq!(
            ids(FIXTURE),
            ["scout", "build", "apply", "integrate", "verify", "review", "decide", "land"]
        );
        assert_eq!(ids(SWITCHED), ["a", "b", "c"]);
    }

    #[test]
    fn scout_settings_are_read() {
        let steps = read_steps(FIXTURE).unwrap();
        let scout = &steps[0];
        assert_eq!(scout.kind, StepKind::Agent);
        assert_eq!(scout.model, SettingValue::Literal("sonnet".into()));
        assert_eq!(scout.session, SettingValue::Literal("work".into()));
        assert_eq!(
            scout.tools,
            Some(vec!["Read".to_string(), "Bash(ssh sab-air gortex:*)".to_string()])
        );
        assert_eq!(scout.call_limit, SettingValue::Literal("15".into()));
        assert!(matches!(scout.prompt, SettingValue::Code(_)));
        let build = &steps[1];
        assert_eq!(build.tools, Some(Vec::new()));
        assert_eq!(build.call_limit, SettingValue::Unset);
        assert_eq!(build.prompt, SettingValue::Literal("Write the diff.".into()));
        assert_eq!(steps[2].kind, StepKind::Code);
        assert_eq!(
            shared_const(FIXTURE, "scout", Setting::Model),
            Some("MODEL".to_string())
        );
    }

    #[test]
    fn call_limit_change_touches_one_number() {
        let out = set_setting(FIXTURE, "scout", Setting::CallLimit, "20", false).unwrap();
        assert_eq!(
            out,
            FIXTURE.replacen("maxToolCalls: 15,", "maxToolCalls: 20,", 1)
        );
    }

    #[test]
    fn shared_model_const_is_written_as_literal_on_one_step() {
        let out = set_setting(FIXTURE, "scout", Setting::Model, "opus", false).unwrap();
        assert_eq!(out, FIXTURE.replacen("model: MODEL,", "model: \"opus\",", 1));
        let steps = read_steps(&out).unwrap();
        assert_eq!(steps[1].model, SettingValue::Literal("sonnet".into()));
    }

    #[test]
    fn code_values_need_an_overwrite() {
        assert!(set_setting(FIXTURE, "scout", Setting::Prompt, "hi", false).is_err());
        let out = set_setting(FIXTURE, "scout", Setting::Prompt, "hi", true).unwrap();
        // The text is written as a function; pi-workflows refuses a bare string.
        assert!(out.contains("prompt: () => \"hi\""), "{out}");
        let steps = read_steps(&out).unwrap();
        assert_eq!(steps[0].prompt, SettingValue::Literal("hi".into()));
        assert_eq!(steps[1].prompt, SettingValue::Literal("Write the diff.".into()));
    }

    #[test]
    fn a_bare_string_prompt_is_rewritten_as_a_function() {
        let bare = FIXTURE.replacen("prompt: () => \"Write the diff.\"", "prompt: \"Write the diff.\"", 1);
        assert_ne!(bare, FIXTURE);
        let out = set_setting(&bare, "build", Setting::Prompt, "New text", false).unwrap();
        assert_eq!(
            out,
            FIXTURE.replacen("() => \"Write the diff.\"", "() => \"New text\"", 1)
        );
    }

    #[test]
    fn a_plain_text_arrow_with_a_parameter_reads_as_text_and_keeps_its_head() {
        let src = set_prompt_code(FIXTURE, "build", "(ctx) => \"Plain.\"").unwrap();
        assert_eq!(
            read_steps(&src).unwrap()[1].prompt,
            SettingValue::Literal("Plain.".into())
        );
        let out = set_setting(&src, "build", Setting::Prompt, "New", false).unwrap();
        assert!(out.contains("prompt: (ctx) => \"New\""), "{out}");
    }

    #[test]
    fn prompt_code_is_written_back_as_code() {
        let out = set_prompt_code(FIXTURE, "build", "(ctx) => scoutPrompt(ctx, false)").unwrap();
        assert_eq!(
            out,
            FIXTURE.replacen("() => \"Write the diff.\"", "(ctx) => scoutPrompt(ctx, false)", 1)
        );
        assert!(matches!(read_steps(&out).unwrap()[1].prompt, SettingValue::Code(_)));
        // A comment at the end does not swallow the comma after the value.
        let out = set_prompt_code(FIXTURE, "build", "() => buildIt() // zz").unwrap();
        assert!(out.contains("prompt: () => buildIt() // zz\n"), "{out}");
        assert_eq!(read_steps(&out).unwrap().len(), read_steps(FIXTURE).unwrap().len());
        assert!(set_prompt_code(FIXTURE, "build", "  ").is_err());
    }

    const SCOUT_FN: &str = r#"function scoutPrompt(ctx: unknown, strict: boolean): string {
  const rule = strict ? "Be strict; no }." : "";
  return `Find the code. ${rule}`;
}"#;

    #[test]
    fn the_function_a_code_prompt_calls_is_found_and_replaced() {
        let expr = "(ctx) => scoutPrompt(ctx, false)";
        let mut src = set_prompt_code(FIXTURE, "scout", expr).unwrap();
        src.push('\n');
        src.push_str(SCOUT_FN);
        src.push('\n');
        assert_eq!(
            prompt_function(&src, expr),
            Some(("scoutPrompt".to_string(), SCOUT_FN.to_string()))
        );
        assert_eq!(prompt_function(&src, "(ctx) => otherPrompt(ctx)"), None);
        assert_eq!(prompt_function(&src, "(ctx) => scoutPrompt(ctx, false).trim()"), None);
        let edited = SCOUT_FN.replace("Find the code.", "Find the tests.");
        let out = set_function(&src, "scoutPrompt", &edited).unwrap();
        assert_eq!(out, src.replace("Find the code.", "Find the tests."));
        assert!(set_function(&src, "scoutPrompt", "").is_err());
        assert!(set_function(&src, "missing", "function missing() {}").is_err());
    }

    #[test]
    fn an_added_step_has_its_prompt_as_a_function() {
        let out = add_agent_step(FIXTURE, Some("build"), "extra").unwrap();
        assert_eq!(
            out.matches("prompt: () =>").count(),
            FIXTURE.matches("prompt: () =>").count() + 1,
            "{out}"
        );
        let steps = read_steps(&out).unwrap();
        let extra = steps.iter().find(|s| s.id == "extra").expect("the new step");
        assert!(matches!(extra.prompt, SettingValue::Literal(_)));
    }

    #[test]
    fn literal_arrow_prompt_keeps_its_form() {
        let out = set_setting(FIXTURE, "build", Setting::Prompt, "New text", false).unwrap();
        assert_eq!(
            out,
            FIXTURE.replacen("() => \"Write the diff.\"", "() => \"New text\"", 1)
        );
    }

    #[test]
    fn missing_key_is_inserted_and_empty_value_removes_it() {
        let out = set_setting(FIXTURE, "build", Setting::CallLimit, "3", false).unwrap();
        let steps = read_steps(&out).unwrap();
        assert_eq!(steps[1].call_limit, SettingValue::Literal("3".into()));
        assert_eq!(steps[1].prompt, SettingValue::Literal("Write the diff.".into()));
        let back = set_setting(&out, "build", Setting::CallLimit, "", false).unwrap();
        assert_eq!(read_steps(&back).unwrap()[1].call_limit, SettingValue::Unset);
        let gone = set_setting(FIXTURE, "scout", Setting::CallLimit, "", false).unwrap();
        assert_eq!(gone, FIXTURE.replacen("      maxToolCalls: 15,\n", "", 1));
    }

    #[test]
    fn tools_are_replaced() {
        let out = set_tools(FIXTURE, "build", &["Read".to_string()]).unwrap();
        assert_eq!(
            read_steps(&out).unwrap()[1].tools,
            Some(vec!["Read".to_string()])
        );
        assert_eq!(out, FIXTURE.replacen("allowedTools: [],", "allowedTools: [\"Read\"],", 1));
    }

    #[test]
    fn removing_a_middle_step_joins_its_neighbours() {
        let out = remove_step(FIXTURE, "apply").unwrap();
        assert_eq!(
            ids(&out),
            ["scout", "build", "integrate", "verify", "review", "decide", "land"]
        );
        assert!(!out.contains("apply"), "{out}");
        assert!(out.contains("{ from: \"build\", to: \"integrate\" }"), "{out}");
    }

    #[test]
    fn removing_the_first_step_moves_start_at() {
        let out = remove_step(FIXTURE, "scout").unwrap();
        assert!(out.contains("startAt: \"build\""), "{out}");
        assert!(!out.contains("\"scout\""), "{out}");
        assert_eq!(ids(&out)[0], "build");
    }

    #[test]
    fn removing_the_last_step_drops_its_edge() {
        let out = remove_step(FIXTURE, "land").unwrap();
        assert!(!out.contains("\"land\""), "{out}");
        assert_eq!(ids(&out).len(), 7);
    }

    #[test]
    fn a_switch_blocks_removal() {
        let err = remove_step(SWITCHED, "b").unwrap_err();
        assert!(err.contains("switch"), "{err}");
    }

    #[test]
    fn added_step_joins_the_edges_around_it() {
        let out = add_step(FIXTURE, Some("build"), "extra").unwrap();
        assert_eq!(
            ids(&out),
            ["scout", "build", "extra", "apply", "integrate", "verify", "review", "decide", "land"]
        );
        assert!(out.contains("{ from: \"build\", to: \"extra\" }"), "{out}");
        assert!(out.contains("{ from: \"extra\", to: \"apply\" }"), "{out}");
        let steps = read_steps(&out).unwrap();
        assert_eq!(steps[2].kind, StepKind::Agent);
        assert_eq!(steps[2].model, SettingValue::Literal("sonnet".into()));
        assert_eq!(steps[2].tools, Some(Vec::new()));
    }

    #[test]
    fn added_first_step_becomes_the_start() {
        let out = add_step(FIXTURE, None, "first").unwrap();
        assert_eq!(ids(&out)[..2], ["first", "scout"]);
        assert!(out.contains("startAt: \"first\""), "{out}");
    }

    #[test]
    fn empty_workflow_has_no_steps_and_takes_new_ones() {
        let empty = empty_workflow("fresh");
        assert!(empty.contains("name: \"fresh\""));
        assert_eq!(ids(&empty), Vec::<String>::new());
        let one = add_step(&empty, None, "first").unwrap();
        assert_eq!(ids(&one), ["first"]);
        assert!(one.contains("startAt: \"first\""), "{one}");
        let two = add_step(&one, Some("first"), "second").unwrap();
        assert_eq!(ids(&two), ["first", "second"]);
        assert!(two.contains("{ from: \"first\", to: \"second\" }"), "{two}");
        let back = remove_step(&two, "first").unwrap();
        assert_eq!(ids(&back), ["second"]);
        assert!(back.contains("startAt: \"second\""), "{back}");
    }
}
