use super::*;

fn lr(
    id: &str,
    source: &str,
    title: &str,
    state: LiveState,
    text: &str,
    age_s: i64,
) -> LiveRow {
    LiveRow {
        session_id: id.into(),
        source: source.into(),
        title: title.into(),
        state,
        text: text.into(),
        age_ms: age_s * 1000,
        ..Default::default()
    }
}

fn kid(
    parent: &str,
    id: &str,
    label: &str,
    state: LiveState,
    text: &str,
    age_s: i64,
) -> LiveRow {
    LiveRow {
        parent_id: Some(parent.into()),
        label: Some(label.into()),
        ..lr(id, "claude", label, state, text, age_s)
    }
}

fn state() -> TracesModalState {
    let mut s = TracesModalState::open_with_hosts(None, vec![]);
    s.mode = Mode::Live;
    s.local_host = "sab-mini".into();
    s.clear_status();
    s
}

fn rows_of(buf: &Buffer, w: u16, h: u16) -> Vec<String> {
    (0..h)
        .map(|y| {
            let mut line = String::new();
            let mut x = 0;
            while x < w {
                let sym = buf[(x, y)].symbol();
                x += sym.width().max(1) as u16;
                line.push_str(sym);
            }
            line.trim_end().to_string()
        })
        .collect()
}

fn snap(s: &mut TracesModalState, w: u16, h: u16, now: Instant) -> Vec<String> {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    render_live_at(&mut buf, area, s, &Theme::current(), now);
    rows_of(&buf, w, h)
}

fn states() -> Vec<LiveRow> {
    let mut v = vec![
        lr(
            "w",
            "claude",
            "Traces packet on Mini",
            LiveState::Waiting,
            "permission: Bash cargo build --release",
            120,
        ),
        lr(
            "p",
            "claude",
            "snapshot tests",
            LiveState::Prompt,
            "your turn",
            60,
        ),
        lr(
            "t",
            "cursor",
            "grok-build",
            LiveState::Tool,
            "Shell cargo test -p xai-grok-traces",
            8,
        ),
        lr("c", "claude", "compactor", LiveState::Compacting, "", 5),
        lr(
            "k",
            "pi",
            "khoj worker",
            LiveState::Working,
            "Bash rg --files",
            1,
        ),
        lr(
            "q",
            "claude",
            "fork lead",
            LiveState::Working,
            "Edit src/views/traces_modal.rs",
            240,
        ),
        lr(
            "f",
            "claude",
            "failed one",
            LiveState::Working,
            "Read x",
            30,
        ),
        lr(
            "u",
            "claude",
            "stuck tool",
            LiveState::Tool,
            "Bash sleep",
            400,
        ),
        lr("d", "pi", "no pid", LiveState::Working, "Read y", 50),
        lr(
            "ww",
            "claude",
            "long wait",
            LiveState::Waiting,
            "permission: Edit a",
            500,
        ),
    ];
    v[0].since_ms = Some(5_000);
    v[2].since_ms = Some(8_000);
    v[2].context_tokens = Some(142_300);
    v[2].context_window = Some(200_000);
    v[3].since_ms = Some(5_000);
    v[5].quiet_ms = 240_000;
    v[5].context_tokens = Some(142_000);
    v[6].failed = true;
    v[7].since_ms = Some(400_000);
    v[7].quiet_ms = 400_000;
    v[8].pid_unknown = true;
    v[9].since_ms = Some(500_000);
    v[9].quiet_ms = 10_000;
    v
}

fn idx(tmp: &tempfile::TempDir) -> (TraceIndex, TraceIndex) {
    let db = tmp.path().join("idx/t.sqlite");
    (
        TraceIndex::open(&db).unwrap(),
        TraceIndex::open(&db).unwrap(),
    )
}

fn receipt(writer: &mut TraceIndex) {
    let r = xai_grok_traces::Receipt {
        source: "claude".into(),
        event: "UserPromptSubmit".into(),
        ..Default::default()
    };
    writer.record_receipt(&r).unwrap();
}

fn with_index(index: Option<TraceIndex>) -> TracesModalState {
    let mut s = TracesModalState::open_with_hosts(index, vec![]);
    s.mode = Mode::Live;
    s.local_host = "sab-mini".into();
    s.clear_status();
    s
}

fn family() -> Vec<LiveRow> {
    vec![
        lr(
            "r",
            "claude",
            "Traces packet on Mini",
            LiveState::Working,
            "Read docs/SPEC.md",
            4,
        ),
        kid(
            "r",
            "k1",
            "Explore index code",
            LiveState::Waiting,
            "permission: Bash rg x",
            3,
        ),
        kid("r", "k2", "review spec", LiveState::Working, "Grep live", 9),
        lr("s", "claude", "other", LiveState::Prompt, "your turn", 70),
    ]
}

fn remote_rows() -> Vec<LiveRow> {
    let mk =
        |id: &str, source: &str, title: &str, st: LiveState, text: &str, age: i64| LiveRow {
            host: Some("sab-air".into()),
            ..lr(&format!("sab-air:{id}"), source, title, st, text, age)
        };
    let mut waiting = mk(
        "a",
        "claude",
        "fork lead",
        LiveState::Waiting,
        "permission: Bash cargo build",
        5,
    );
    waiting.since_ms = Some(5_000);
    let mut tool = mk(
        "b",
        "pi",
        "khoj worker",
        LiveState::Tool,
        "Bash rg --files",
        2,
    );
    tool.since_ms = Some(25_000);
    vec![
        waiting,
        tool,
        mk(
            "c",
            "claude",
            "docs sweep",
            LiveState::Working,
            "Read README.md",
            40,
        ),
    ]
}

fn scenarios() -> Vec<(&'static str, Vec<String>)> {
    let t0 = Instant::now();
    let ago = |s: u64| t0 - Duration::from_secs(s);
    let mut out = Vec::new();
    let mut s = state();
    s.set_live(states(), vec![]);
    out.push(("w120", snap(&mut s, 120, 11, t0)));
    out.push(("w80", snap(&mut s, 80, 11, t0)));
    out.push(("w50", snap(&mut s, 50, 11, t0)));
    out.push(("w36", snap(&mut s, 36, 4, t0)));

    let mut s = state();
    s.set_live(family(), vec![]);
    out.push(("children expanded, waiting child", snap(&mut s, 100, 6, t0)));
    s.live_collapsed.insert("r".into());
    out.push((
        "children collapsed (+2, root shows warn)",
        snap(&mut s, 100, 6, t0),
    ));
    s.live_collapsed.clear();
    s.live_sel = Some("k1".into());
    out.push(("child selected", snap(&mut s, 100, 6, t0)));

    let mut s = state();
    let mut parent = lr("p1", "claude", "bg parent", LiveState::Working, "Read x", 3);
    parent.bg = 2;
    parent.context_tokens = Some(90_400);
    let mut idle = lr(
        "p2",
        "claude",
        "idle parent",
        LiveState::Prompt,
        "your turn",
        20,
    );
    idle.bg = 1;
    s.set_live(vec![parent, idle], vec![]);
    out.push(("bg parents", snap(&mut s, 100, 4, t0)));

    let mut s = state();
    let mut rcpt = lr(
        "cursor:rcpt:abc",
        "cursor",
        "grok-build",
        LiveState::Working,
        "Shell ls",
        2,
    );
    rcpt.context_tokens = None;
    let mut chat = lr(
        "cur2",
        "cursor",
        "chat with transcript",
        LiveState::Working,
        "Edit a.rs",
        6,
    );
    chat.context_tokens = Some(33_000);
    chat.context_window = Some(128_000);
    s.set_live(vec![rcpt, chat], vec![]);
    out.push(("cursor receipt-only and with ctx", snap(&mut s, 100, 4, t0)));

    let mut s = state();
    s.set_live(
        vec![lr(
            "l1",
            "claude",
            "local one",
            LiveState::Working,
            "Read a",
            20,
        )],
        vec![("sab@sab-air", remote_rows(), ago(0), true, None)],
    );
    out.push(("remote ok, interleaved", snap(&mut s, 100, 6, t0)));
    s.live_sel = Some("sab-air:b".into());
    out.push(("remote selected", snap(&mut s, 100, 6, t0)));

    let mut s = state();
    s.set_live(
        vec![lr(
            "l1",
            "claude",
            "local one",
            LiveState::Working,
            "Read a",
            20,
        )],
        vec![("sab@sab-air", remote_rows(), ago(3), true, None)],
    );
    out.push((
        "remote fresh fetch 3s ago: waiting first, age 8s",
        snap(&mut s, 100, 6, t0),
    ));

    let mut s = state();
    s.set_live(
        vec![lr(
            "l1",
            "claude",
            "local one",
            LiveState::Working,
            "Read a",
            20,
        )],
        vec![("sab@sab-air", remote_rows(), ago(8), false, None)],
    );
    out.push((
        "remote failed, cached rows advanced 8s",
        snap(&mut s, 100, 6, t0),
    ));

    let mut s = state();
    s.set_live(
        vec![lr(
            "l1",
            "claude",
            "local one",
            LiveState::Working,
            "Read a",
            20,
        )],
        vec![(
            "sab@sab-air",
            vec![],
            ago(0),
            true,
            Some("sab-air: update grok-traces (live_schema none)"),
        )],
    );
    out.push(("remote gated note", snap(&mut s, 100, 5, t0)));

    let mut s = state();
    s.set_live(
        vec![lr(
            "l1",
            "claude",
            "local one",
            LiveState::Working,
            "Read a",
            20,
        )],
        vec![],
    );
    s.hosts = vec!["sab@sab-air".into()];
    out.push(("host before first result", snap(&mut s, 100, 3, t0)));

    let mut s = state();
    s.set_live(
        vec![lr(
            "o",
            "claude",
            "child of gone",
            LiveState::Working,
            "Read a",
            5,
        )],
        vec![],
    );
    s.live_rows[0].parent_id = Some("gone".into());
    s.live_titles
        .insert("gone".into(), "the parent title".into());
    out.push(("orphan", snap(&mut s, 100, 3, t0)));

    let mut s = state();
    s.set_live(states(), vec![]);
    s.live_query = "BASH".into();
    out.push(("filter bash", snap(&mut s, 100, 6, t0)));
    s.live_query = "zzz".into();
    out.push(("no match", snap(&mut s, 100, 3, t0)));
    s.live_query.clear();
    s.typing = Typing::Live;
    s.live_query = "fo".into();
    out.push(("typing line", snap(&mut s, 100, 8, t0)));

    let mut s = state();
    s.standalone = true;
    s.set_live(
        vec![lr(
            "l1",
            "claude",
            "local one",
            LiveState::Working,
            "Read a",
            20,
        )],
        vec![],
    );
    out.push(("standalone hints", snap(&mut s, 100, 4, t0)));

    let mut s = state();
    let mut bb = lr("v1", "claude", "docs sweep", LiveState::Working, "Read a", 4);
    bb.via = Some("bb".into());
    let mut herdr = lr(
        "v2",
        "claude",
        "a title that is much too long for the cell",
        LiveState::Working,
        "Read b",
        5,
    );
    herdr.via = Some("herdr".into());
    let mut cur = lr("v3", "cursor", "grok-build", LiveState::Working, "Shell ls", 6);
    cur.via = Some("cursor".into());
    s.set_live(vec![bb, herdr, cur], vec![]);
    out.push(("via bb, herdr; none on cursor", snap(&mut s, 100, 5, t0)));

    let mut s = state();
    s.set_live(
        vec![lr(
            "a",
            "claude",
            "日本語のタイトルがとても長い",
            LiveState::Tool,
            "Shell echo ünïcode",
            3,
        )],
        vec![],
    );
    s.live_rows[0].since_ms = Some(40_000);
    out.push(("wide chars align", snap(&mut s, 80, 3, t0)));

    let mut s = state();
    s.standalone = true;
    s.set_live(family(), vec![]);
    out.push(("live expanded hjkl", snap(&mut s, 100, 6, t0)));
    s.live_sel = Some("r".into());
    press(&mut s, KeyCode::Char('h'));
    out.push(("live after h", snap(&mut s, 100, 6, t0)));
    out
}

fn frozen() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            "w120",
            vec![
                r#" grok live · 10 agents · 2 waiting                                                                           sab-mini ●"#,
                r#" ⚠  claude  Traces packet on Mini                      permission: Bash cargo build --release                    2m"#,
                r#" ⚠? claude  long wait                                  permission: Edit a                                        8m"#,
                r#" ○  claude  snapshot tests                             your turn                                                 1m"#,
                r#" ●  pi      khoj worker                                Bash rg --files                                           1s"#,
                r#" ⟳  claude  compactor                                  compacting · 5s                                           5s"#,
                r#" ▶  cursor  grok-build                   ctx 142k/200k Shell cargo test -p xai-grok-traces · 8s                  8s"#,
                r#" ●  claude  failed one                                 Read x                                                   30s ✗"#,
                r#" ●  pi      no pid                                     Read y                                                   50s pid?"#,
                r#" ◌  claude  fork lead                    ctx 142k      quiet · Edit src/views/traces_modal.rs                    4m"#,
                r#" ⏳ claude  stuck tool                                 Bash sleep · 6m                                           6m ?"#,
            ],
        ),
        (
            "w80",
            vec![
                r#" grok live · 10 agents · 2 waiting                                   sab-mini ●"#,
                r#" ⚠  claude  Traces packet on…    permission: Bash cargo build…           2m"#,
                r#" ⚠? claude  long wait            permission: Edit a                      8m"#,
                r#" ○  claude  snapshot tests       your turn                               1m"#,
                r#" ●  pi      khoj worker          Bash rg --files                         1s"#,
                r#" ⟳  claude  compactor            compacting · 5s                         5s"#,
                r#" ▶  cursor  grok-build           Shell cargo test -p xai-grok-traces…    8s"#,
                r#" ●  claude  failed one           Read x                                 30s ✗"#,
                r#" ●  pi      no pid               Read y                                 50s pid?"#,
                r#" ◌  claude  fork lead            quiet · Edit…                           4m"#,
                r#" ⏳ claude  stuck tool           Bash sleep · 6m                         6m ?"#,
            ],
        ),
        (
            "w50",
            vec![
                r#" grok live · 10 agents · 2 waiting     sab-mini ●"#,
                r#" ⚠  claude  Traces packet… permission:…    2m"#,
                r#" ⚠? claude  long wait      permission:…    8m"#,
                r#" ○  claude  snapshot tests your turn       1m"#,
                r#" ●  pi      khoj worker    Bash rg…        1s"#,
                r#" ⟳  claude  compactor      compacting ·…   5s"#,
                r#" ▶  cursor  grok-build     Shell cargo…    8s"#,
                r#" ●  claude  failed one     Read x         30s ✗"#,
                r#" ●  pi      no pid         Read y         50s pid?"#,
                r#" ◌  claude  fork lead      quiet · Edit…   4m"#,
                r#" ⏳ claude  stuck tool     Bash sleep ·…   6m ?"#,
            ],
        ),
        (
            "w36",
            vec![
                r#" grok live · 10 agents…  sab-mini ●"#,
                r#" ⚠  Traces packet… permis…   2m"#,
                r#" ⚠? long wait      permis…   8m"#,
                r#" ○  snapshot tests your…     1m"#,
            ],
        ),
        (
            "children expanded, waiting child",
            vec![
                r#" grok live · 4 agents · 1 waiting                                                        sab-mini ●"#,
                r#" ○  claude  other                                      your turn                             1m"#,
                r#" ●  claude  Traces packet on Mini                      Read docs/SPEC.md                     4s"#,
                r#"   ⚠  claude  Explore index code                       permission: Bash rg x                 3s"#,
                r#"   ●  claude  review spec                              Grep live                             9s"#,
                r#""#,
            ],
        ),
        (
            "children collapsed (+2, root shows warn)",
            vec![
                r#" grok live · 4 agents · 1 waiting                                                        sab-mini ●"#,
                r#" ○  claude  other                                      your turn                             1m"#,
                r#" ⚠  claude  Traces packet on Mini +2                   Read docs/SPEC.md                     4s"#,
                r#""#,
                r#""#,
                r#""#,
            ],
        ),
        (
            "child selected",
            vec![
                r#" grok live · 4 agents · 1 waiting                                                        sab-mini ●"#,
                r#" ○  claude  other                                      your turn                             1m"#,
                r#" ●  claude  Traces packet on Mini                      Read docs/SPEC.md                     4s"#,
                r#"   ⚠  claude  Explore index code                       permission: Bash rg x                 3s"#,
                r#"   ●  claude  review spec                              Grep live                             9s"#,
                r#""#,
            ],
        ),
        (
            "bg parents",
            vec![
                r#" grok live · 2 agents                                                                    sab-mini ●"#,
                r#" ○  claude  idle parent                                your turn · 1 bg                     20s"#,
                r#" ●  claude  bg parent                    ctx 90k       2 bg · Read x                         3s"#,
                r#""#,
            ],
        ),
        (
            "cursor receipt-only and with ctx",
            vec![
                r#" grok live · 2 agents                                                                    sab-mini ●"#,
                r#" ●  cursor  grok-build                                 Shell ls                              2s"#,
                r#" ●  cursor  chat with transcript         ctx 33k/128k  Edit a.rs                             6s"#,
                r#""#,
            ],
        ),
        (
            "remote ok, interleaved",
            vec![
                r#" grok live · 4 agents · 1 waiting                                              sab-mini ● sab-air ●"#,
                r#" ⚠  claude  sab-air: fork lead                         permission: Bash cargo build          5s"#,
                r#" ▶  pi      sab-air: khoj worker                       Bash rg --files · 25s                 2s"#,
                r#" ●  claude  local one                                  Read a                               20s"#,
                r#" ●  claude  sab-air: docs sweep                        Read README.md                       40s"#,
                r#""#,
            ],
        ),
        (
            "remote selected",
            vec![
                r#" grok live · 4 agents · 1 waiting                                              sab-mini ● sab-air ●"#,
                r#" ⚠  claude  sab-air: fork lead                         permission: Bash cargo build          5s"#,
                r#" ▶  pi      sab-air: khoj worker                       Bash rg --files · 25s                 2s"#,
                r#" ●  claude  local one                                  Read a                               20s"#,
                r#" ●  claude  sab-air: docs sweep                        Read README.md                       40s"#,
                r#""#,
            ],
        ),
        (
            "remote fresh fetch 3s ago: waiting first, age 8s",
            vec![
                r#" grok live · 4 agents · 1 waiting                                              sab-mini ● sab-air ●"#,
                r#" ⚠  claude  sab-air: fork lead                         permission: Bash cargo build          8s"#,
                r#" ▶  pi      sab-air: khoj worker                       Bash rg --files · 28s                 5s"#,
                r#" ●  claude  local one                                  Read a                               20s"#,
                r#" ●  claude  sab-air: docs sweep                        Read README.md                       43s"#,
                r#""#,
            ],
        ),
        (
            "remote failed, cached rows advanced 8s",
            vec![
                r#" grok live · 4 agents · 1 waiting                                              sab-mini ● sab-air ✗"#,
                r#" ⚠  claude  sab-air: fork lead                         permission: Bash cargo build         13s"#,
                r#" ⏳ pi      sab-air: khoj worker                       Bash rg --files · 33s                10s"#,
                r#" ●  claude  local one                                  Read a                               20s"#,
                r#" ●  claude  sab-air: docs sweep                        Read README.md                       48s"#,
                r#""#,
            ],
        ),
        (
            "remote gated note",
            vec![
                r#" grok live · 1 agent                                                           sab-mini ● sab-air ●"#,
                r#"sab-air: update grok-traces (live_schema none)"#,
                r#" ●  claude  local one                                  Read a                               20s"#,
                r#""#,
                r#""#,
            ],
        ),
        (
            "host before first result",
            vec![
                r#" grok live · 1 agent                                                           sab-mini ● sab-air …"#,
                r#" ●  claude  local one                                  Read a                               20s"#,
                r#""#,
            ],
        ),
        (
            "orphan",
            vec![
                r#" grok live · 1 agent                                                                     sab-mini ●"#,
                r#" ●  claude  ↑ the parent title                         Read a                                5s"#,
                r#""#,
            ],
        ),
        (
            "filter bash",
            vec![
                r#" grok live · 3 agents · 1 waiting                                                        sab-mini ●"#,
                r#" ⚠  claude  Traces packet on Mini                      permission: Bash cargo build…         2m"#,
                r#" ●  pi      khoj worker                                Bash rg --files                       1s"#,
                r#" ⏳ claude  stuck tool                                 Bash sleep · 6m                       6m ?"#,
                r#""#,
                r#" /BASH   esc clear"#,
            ],
        ),
        (
            "no match",
            vec![
                r#" grok live · 0 agents                                                                    sab-mini ●"#,
                r#" no match"#,
                r#" /zzz   esc clear"#,
            ],
        ),
        (
            "typing line",
            vec![
                r#" grok live · 1 agent                                                                     sab-mini ●"#,
                r#" ◌  claude  fork lead                    ctx 142k      quiet · Edit…                         4m"#,
                r#""#,
                r#""#,
                r#""#,
                r#""#,
                r#""#,
                r#" /fo▏"#,
            ],
        ),
        (
            "standalone hints",
            vec![
                r#" grok live · 1 agent                                                                     sab-mini ●"#,
                r#" ●  claude  local one                                  Read a                               20s"#,
                r#""#,
                r#" enter open   j/k   h/l fold   / search   q quit"#,
            ],
        ),
        (
            "via bb, herdr; none on cursor",
            vec![
                r#" grok live · 3 agents                                                                    sab-mini ●"#,
                r#" ●  claude  docs sweep via bb                          Read a                                4s"#,
                r#" ●  claude  a title that is… via herdr                 Read b                                5s"#,
                r#" ●  cursor  grok-build                                 Shell ls                              6s"#,
                r#""#,
            ],
        ),
        (
            "wide chars align",
            vec![
                r#" grok live · 1 agent                                                 sab-mini ●"#,
                r#" ⏳ claude  日本語のタイトルが…  Shell echo ünïcode · 40s                3s"#,
                r#""#,
            ],
        ),
        (
            "live expanded hjkl",
            vec![
                r#" grok live · 4 agents · 1 waiting                                                        sab-mini ●"#,
                r#" ○  claude  other                                      your turn                             1m"#,
                r#" ●  claude  Traces packet on Mini                      Read docs/SPEC.md                     4s"#,
                r#"   ⚠  claude  Explore index code                       permission: Bash rg x                 3s"#,
                r#"   ●  claude  review spec                              Grep live                             9s"#,
                r#" enter open   j/k   h/l fold   / search   q quit"#,
            ],
        ),
        (
            "live after h",
            vec![
                r#" grok live · 4 agents · 1 waiting                                                        sab-mini ●"#,
                r#" ○  claude  other                                      your turn                             1m"#,
                r#" ⚠  claude  Traces packet on Mini +2                   Read docs/SPEC.md                     4s"#,
                r#""#,
                r#""#,
                r#" enter open   j/k   h/l fold   / search   q quit"#,
            ],
        ),
    ]
}

#[test]
#[ignore = "regenerates the frozen snapshots: cargo test live_tests::dump -- --ignored --nocapture"]
fn dump() {
    for (name, rows) in scenarios() {
        eprintln!("@@ {name}");
        for r in rows {
            eprintln!("|{r}");
        }
    }
}

#[test]
fn snapshots_match() {
    let got = scenarios();
    let want = frozen();
    assert_eq!(got.len(), want.len());
    for ((gn, g), (wn, w)) in got.iter().zip(&want) {
        assert_eq!(gn, wn);
        assert_eq!(
            g.iter().map(String::as_str).collect::<Vec<_>>(),
            *w,
            "snapshot {gn}"
        );
    }
}

fn press(s: &mut TracesModalState, code: KeyCode) -> InputOutcome {
    handle_traces_key(s, &KeyEvent::new(code, KeyModifiers::NONE))
}

fn ids(s: &TracesModalState) -> Vec<String> {
    s.live_view(Instant::now())
        .lines
        .iter()
        .map(|l| l.row.session_id.clone())
        .collect()
}

#[test]
fn fit_is_exact_width_and_never_panics() {
    assert_eq!(fit("", 5), "     ");
    assert_eq!(fit("abc", 0), "");
    assert_eq!(fit("abc", 5), "abc  ");
    assert_eq!(fit("hello world foo", 8), "hello…  ");
    assert_eq!(fit("averyveryverylongword", 8), "averyve…");
    assert_eq!(fit("日本語のタイトル", 7), "日本語…");
    assert_eq!(fit("日本語のタイトル", 8).width(), 8);
    assert_eq!(fit("abcdef", 1), "…");
    assert_eq!(cut("✗ ? pid?", 4), "✗ ?…");
    assert_eq!(cut("✗", 4), "✗   ");
}

#[test]
fn empty_states() {
    let t0 = Instant::now();
    let tmp = tempfile::tempdir().unwrap();
    let (mut writer, reader) = idx(&tmp);
    let mut s = with_index(Some(reader));
    assert_eq!(snap(&mut s, 100, 4, t0)[1], " no live agents", "before the first fold");
    s.fold_now(now_ms());
    let rows = snap(&mut s, 100, 4, t0);
    assert_eq!(
        rows[1],
        " no live agents · 0 hook receipts in the last hour · grok-traces doctor"
    );
    assert_eq!(
        rows[2],
        " install hooks: crates/codegen/xai-grok-traces/hooks/install.sh --apply"
    );
    receipt(&mut writer);
    s.fold_now(now_ms());
    let rows = snap(&mut s, 100, 4, t0);
    assert_eq!(
        rows[1],
        " no live agents · 1 hook receipt in the last hour · grok-traces doctor"
    );
    assert_eq!(rows[2], "");
    receipt(&mut writer);
    receipt(&mut writer);
    s.fold_now(now_ms());
    assert_eq!(
        snap(&mut s, 100, 4, t0)[1],
        " no live agents · 3 hook receipts in the last hour · grok-traces doctor"
    );
    let mut none = with_index(None);
    assert_eq!(snap(&mut none, 100, 3, t0)[1], " no live agents · no index");
    none.live_query = "x".into();
    assert_eq!(snap(&mut none, 100, 3, t0)[1], " no match");
}

#[test]
fn tripped_index_says_so_and_the_body_still_renders() {
    let t0 = Instant::now();
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("idx/t.sqlite");
    let limits = xai_grok_traces::Limits {
        ceiling: 1,
        ..Default::default()
    };
    let ix = TraceIndex::open_with_limits(&db, None, limits).unwrap();
    assert!(ix.health().is_some());
    let mut s = with_index(Some(ix));
    s.set_live(
        vec![lr(
            "l1",
            "claude",
            "local one",
            LiveState::Working,
            "Read a",
            20,
        )],
        vec![],
    );
    let rows = snap(&mut s, 100, 3, t0);
    eprintln!("tripped: {rows:#?}");
    assert!(rows[0].starts_with(" index tripped · grok-traces doctor --reset"));
    assert!(rows[1].contains("local one"));
}

#[test]
fn overflow_keeps_the_selected_last_row_visible_and_highlighted() {
    let t0 = Instant::now();
    let mut s = state();
    let rows: Vec<LiveRow> = (0..50)
        .map(|i| {
            lr(
                &format!("a{i:02}"),
                "claude",
                &format!("agent {i:02}"),
                LiveState::Working,
                "Read x",
                i,
            )
        })
        .collect();
    s.set_live(rows, vec![]);
    s.live_sel = Some("a49".into());
    let area = Rect::new(0, 0, 100, 20);
    let mut buf = Buffer::empty(area);
    // Pinned RGB theme: `current()` is terminal-detected and bandless (Reset colors) under TERM=dumb.
    let theme = Theme::groknight();
    render_live_at(&mut buf, area, &mut s, &theme, t0);
    let out = rows_of(&buf, 100, 20);
    assert!(out[19].contains("agent 49"), "{out:#?}");
    assert!(out[1].contains("agent 31"), "{out:#?}");
    assert_eq!(buf[(5, 19)].bg, theme.bg_highlight);
    assert_ne!(buf[(5, 18)].bg, theme.bg_highlight);
}

#[test]
fn keys_collapse_move_and_back() {
    let mut s = state();
    s.set_live(family(), vec![]);
    assert_eq!(ids(&s), ["s", "r", "k1", "k2"]);
    press(&mut s, KeyCode::Char('j'));
    assert_eq!(s.live_sel.as_deref(), Some("r"));
    press(&mut s, KeyCode::Char('c'));
    assert_eq!(ids(&s), ["s", "r"], "collapsed");
    press(&mut s, KeyCode::Char('c'));
    assert_eq!(ids(&s), ["s", "r", "k1", "k2"], "expanded again");
    press(&mut s, KeyCode::Char('j'));
    assert_eq!(s.live_sel.as_deref(), Some("k1"));
    press(&mut s, KeyCode::Char('c'));
    assert_eq!(
        s.live_sel.as_deref(),
        Some("r"),
        "c on a child collapses the root and selects it"
    );
    assert_eq!(ids(&s), ["s", "r"]);
    s.live_wheel(true);
    assert_eq!(s.live_sel.as_deref(), Some("r"), "clamped at the last row");
    s.live_wheel(false);
    assert_eq!(s.live_sel.as_deref(), Some("s"));
}

#[test]
fn hjkl_folds_the_live_screen() {
    let mut s = state();
    s.set_live(family(), vec![]);
    s.live_sel = Some("r".into());
    assert!(matches!(press(&mut s, KeyCode::Char('l')), InputOutcome::Unchanged));
    assert_eq!(ids(&s), ["s", "r", "k1", "k2"]);
    assert!(s.live_collapsed.is_empty());

    assert!(matches!(press(&mut s, KeyCode::Char('h')), InputOutcome::Changed));
    assert_eq!(ids(&s), ["s", "r"]);
    assert!(s.live_collapsed.contains("r"));
    assert_eq!(s.live_sel.as_deref(), Some("r"));

    assert!(matches!(press(&mut s, KeyCode::Char('h')), InputOutcome::Unchanged));
    assert!(s.live_collapsed.contains("r"));

    assert!(matches!(press(&mut s, KeyCode::Char('l')), InputOutcome::Changed));
    assert_eq!(ids(&s), ["s", "r", "k1", "k2"]);
    assert!(!s.live_collapsed.contains("r"));
    assert_eq!(s.live_sel.as_deref(), Some("r"));

    assert!(matches!(press(&mut s, KeyCode::Right), InputOutcome::Unchanged));
    assert!(matches!(press(&mut s, KeyCode::Left), InputOutcome::Changed));
    assert_eq!(ids(&s), ["s", "r"]);
    assert_eq!(s.live_sel.as_deref(), Some("r"));
    assert!(matches!(press(&mut s, KeyCode::Left), InputOutcome::Unchanged));
    assert!(matches!(press(&mut s, KeyCode::Right), InputOutcome::Changed));
    assert_eq!(ids(&s), ["s", "r", "k1", "k2"]);
    assert_eq!(s.live_sel.as_deref(), Some("r"));

    s.live_sel = Some("k1".into());
    assert!(matches!(press(&mut s, KeyCode::Char('l')), InputOutcome::Unchanged));
    assert_eq!(ids(&s), ["s", "r", "k1", "k2"]);
    assert!(matches!(press(&mut s, KeyCode::Char('h')), InputOutcome::Changed));
    assert_eq!(s.live_sel.as_deref(), Some("r"));
    assert_eq!(ids(&s), ["s", "r"]);

    assert!(matches!(press(&mut s, KeyCode::Right), InputOutcome::Changed));
    s.live_sel = Some("k2".into());
    assert!(matches!(press(&mut s, KeyCode::Left), InputOutcome::Changed));
    assert_eq!(s.live_sel.as_deref(), Some("r"));
    assert_eq!(ids(&s), ["s", "r"]);

    s.live_sel = Some("s".into());
    assert!(matches!(press(&mut s, KeyCode::Char('h')), InputOutcome::Unchanged));
    assert!(matches!(press(&mut s, KeyCode::Char('l')), InputOutcome::Unchanged));
    assert!(matches!(press(&mut s, KeyCode::Left), InputOutcome::Unchanged));
    assert!(matches!(press(&mut s, KeyCode::Right), InputOutcome::Unchanged));
    assert!(!s.live_collapsed.contains("s"), "a childless root is not recorded");
}

#[test]
fn shortcut_labels_name_hjkl_fold() {
    let mut s = state();
    s.set_live(family(), vec![]);
    s.live_sel = Some("r".into());
    let labels: Vec<_> = shortcuts(&s, u16::MAX).iter().map(|sc| sc.label).collect();
    assert!(labels.contains(&"h/l fold"), "{labels:?}");
    assert!(labels.contains(&"c fold") && labels.contains(&"o open"), "{labels:?}");
    assert!(!labels.iter().any(|label| label.starts_with('q')), "q stays unlisted: {labels:?}");
}

#[test]
fn q_goes_back_in_traces_and_exits_standalone() {
    let mut s = state();
    press(&mut s, KeyCode::Char('q'));
    assert_eq!(s.mode, Mode::List);
    assert!(!s.live_wants_exit());
    let mut s = state();
    s.standalone = true;
    press(&mut s, KeyCode::Char('q'));
    assert_eq!(s.mode, Mode::Live);
    assert!(s.live_wants_exit());
}

#[test]
fn esc_standalone_sets_wants_exit() {
    let mut s = state();
    s.standalone = true;
    press(&mut s, KeyCode::Esc);
    assert!(s.live_wants_exit());
}

#[test]
fn esc_with_query_clears_not_exits() {
    let mut s = state();
    s.standalone = true;
    s.live_query = "bash".into();
    press(&mut s, KeyCode::Esc);
    assert!(s.live_query.is_empty());
    assert!(!s.live_wants_exit());
    press(&mut s, KeyCode::Esc);
    assert!(s.live_wants_exit());
}

#[test]
fn slash_filters_and_keeps_parents_of_matching_children() {
    let mut s = state();
    s.set_live(family(), vec![]);
    press(&mut s, KeyCode::Char('/'));
    assert_eq!(s.typing, Typing::Live);
    for c in "explore".chars() {
        press(&mut s, KeyCode::Char(c));
    }
    assert_eq!(ids(&s), ["r", "k1"], "child match keeps its parent");
    press(&mut s, KeyCode::Enter);
    assert_eq!(s.typing, Typing::No);
    assert_eq!(s.live_query, "explore");
    press(&mut s, KeyCode::Esc);
    assert_eq!(ids(&s).len(), 4);
    press(&mut s, KeyCode::Char('/'));
    press(&mut s, KeyCode::Char('x'));
    press(&mut s, KeyCode::Esc);
    assert_eq!(
        (s.typing, s.live_query.as_str()),
        (Typing::No, ""),
        "Esc while typing clears and stops"
    );
}

#[test]
fn selection_survives_a_refold_that_reorders_rows() {
    let mut s = state();
    s.set_live(
        vec![
            lr("a", "claude", "A", LiveState::Working, "x", 1),
            lr("b", "claude", "B", LiveState::Working, "x", 2),
            lr("c", "claude", "C", LiveState::Working, "x", 3),
        ],
        vec![],
    );
    s.live_sel = Some("b".into());
    s.live_pos(&s.live_view(Instant::now()).lines);
    assert_eq!(s.live_sel_idx, 1);
    let rows = vec![
        lr("a", "claude", "A", LiveState::Working, "x", 9),
        lr("b", "claude", "B", LiveState::Working, "x", 0),
        lr("c", "claude", "C", LiveState::Working, "x", 3),
    ];
    s.apply_fold(LiveFold {
        rows: Ok(rows),
        ..fold0()
    });
    let v = s.live_view(Instant::now());
    assert_eq!(s.live_pos(&v.lines), Some(0));
    assert_eq!(s.live_sel.as_deref(), Some("b"));
    // The selected row vanishes: the row now at the same position is selected.
    s.apply_fold(LiveFold {
        rows: Ok(vec![
            lr("a", "claude", "A", LiveState::Working, "x", 9),
            lr("c", "claude", "C", LiveState::Working, "x", 3),
        ]),
        ..fold0()
    });
    let v = s.live_view(Instant::now());
    assert_eq!(s.live_pos(&v.lines), Some(0));
    assert_eq!(
        s.live_sel.as_deref(),
        Some("b"),
        "a fallback row does not replace the user's selection"
    );
    // It comes back, and is selected again.
    s.apply_fold(LiveFold {
        rows: Ok(vec![
            lr("a", "claude", "A", LiveState::Working, "x", 9),
            lr("b", "claude", "B", LiveState::Working, "x", 0),
        ]),
        ..fold0()
    });
    let v = s.live_view(Instant::now());
    assert_eq!(s.live_pos(&v.lines).map(|i| v.lines[i].row.session_id.as_str()), Some("b"));
}

fn fold0() -> LiveFold {
    LiveFold {
        generation: 0,
        at: Instant::now(),
        rows: Ok(Vec::new()),
        titles: HashMap::new(),
        receipts_hour: 0,
        receipts_any: None,
    }
}

#[test]
fn via_suffix_is_gray() {
    let t0 = Instant::now();
    let mut s = state();
    let mut r = lr("v", "claude", "docs sweep", LiveState::Working, "x", 1);
    r.via = Some("bb".into());
    s.set_live(vec![r], vec![]);
    let area = Rect::new(0, 0, 100, 3);
    let mut buf = Buffer::empty(area);
    // Pinned RGB theme: `current()` is terminal-detected and bandless (Reset colors) under TERM=dumb.
    let theme = Theme::groknight();
    render_live_at(&mut buf, area, &mut s, &theme, t0);
    let row = rows_of(&buf, 100, 3)[1].clone();
    let x = row[..row.find("via").unwrap()].chars().count() as u16;
    assert_eq!(buf[(x, 1)].fg, theme.gray);
    assert_ne!(buf[(x - 3, 1)].fg, theme.gray);
}

#[test]
fn local_rows_age_since_their_fold() {
    let t0 = Instant::now();
    let mut s = state();
    s.set_live(vec![lr("a", "claude", "A", LiveState::Working, "x", 5)], vec![]);
    s.live_fold_at = t0 - Duration::from_secs(8);
    let v = s.live_view(t0);
    assert_eq!(live::fmt_age(live::age_ms(&v.lines[0].row, 0)), "13s");
    s.live_fold_at = t0;
    let v = s.live_view(t0);
    assert_eq!(live::fmt_age(live::age_ms(&v.lines[0].row, 0)), "5s");
}

#[test]
fn q_in_traces_clears_the_live_query() {
    let mut s = state();
    s.live_query = "bash".into();
    press(&mut s, KeyCode::Char('q'));
    assert_eq!(s.mode, Mode::List);
    assert!(s.live_query.is_empty());
}

#[test]
fn narrow_header_keeps_the_local_host_and_drops_remotes_first() {
    let t0 = Instant::now();
    let mut s = state();
    s.set_live(
        states(),
        vec![("sab@sab-air", vec![], t0, true, None)],
    );
    let wide = snap(&mut s, 60, 2, t0);
    assert!(wide[0].ends_with("sab-mini ● sab-air ●"), "{:?}", wide[0]);
    let mid = snap(&mut s, 50, 2, t0);
    assert!(mid[0].ends_with("sab-mini ●") && !mid[0].contains("sab-air"), "{:?}", mid[0]);
    let tight = snap(&mut s, 30, 2, t0);
    assert!(tight[0].ends_with("sab-mini ●"), "{:?}", tight[0]);
    assert!(tight[0].contains("grok live"), "{:?}", tight[0]);
    let tiny = snap(&mut s, 8, 2, t0);
    assert!(tiny[0].width() <= 8);
}

#[test]
fn a_gated_host_shows_no_cached_rows_after_a_later_error() {
    let mut s = state();
    s.hosts = vec!["sab@sab-air.invalid".into()];
    let ok = |rows: Vec<LiveRow>, note: Option<&str>| LiveHostResult {
        target: "sab@sab-air.invalid".into(),
        result: Ok(Fetched { rows, note: note.map(String::from) }),
    };
    let err = || LiveHostResult {
        target: "sab@sab-air.invalid".into(),
        result: Err(remote::Error::Unreachable { host: "sab@sab-air.invalid".into(), detail: "down".into() }),
    };
    s.apply_live_host(ok(vec![], Some("sab-air: update grok-traces")));
    assert!(s.remote_live["sab@sab-air.invalid"].gated);
    s.apply_live_host(err());
    let r = &s.remote_live["sab@sab-air.invalid"];
    assert!(r.rows.is_empty() && !r.ok && r.gated);
    assert!(r.note.is_some(), "the note is kept");
    s.apply_live_host(ok(remote_rows(), None));
    let r = &s.remote_live["sab@sab-air.invalid"];
    assert!(!r.gated && r.ok && r.rows.len() == 3);
}

fn pi_state() -> (tempfile::TempDir, TracesModalState, String) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("pi");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.jsonl"), "{\"type\":\"message\",\"timestamp\":\"2026-10-01T00:00:01Z\",\"message\":{\"role\":\"user\",\"content\":\"task a\"}}\n").unwrap();
    let roots = [xai_grok_traces::Root {
        id: "pi".into(),
        source: "pi".into(),
        path: dir,
        format: xai_grok_traces::Format::Jsonl,
        file_name: None,
    }];
    let db = tmp.path().join("idx/t.sqlite");
    TraceIndex::open(&db).unwrap().scan(&roots).unwrap();
    let mut s = with_index(Some(TraceIndex::open(&db).unwrap()));
    s.show_all = true;
    s.refresh();
    let id = s.sessions[0].id.clone();
    (tmp, s, id)
}

#[test]
fn o_opens_the_trajectory_and_esc_returns_to_live_with_the_selection() {
    let (_tmp, mut s, id) = pi_state();
    s.set_live(
        vec![
            lr(&id, "pi", "task a", LiveState::Working, "x", 1),
            lr("zz", "pi", "other", LiveState::Working, "x", 5),
        ],
        vec![],
    );
    press(&mut s, KeyCode::Char('j'));
    assert_eq!(s.live_sel.as_deref(), Some("zz"));
    press(&mut s, KeyCode::Char('k'));
    let open = handle_traces_key(&mut s, &KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE));
    assert!(matches!(open, InputOutcome::Action(Action::TracesOpenClaude(r)) if r.id == id && r.source == "pi" && r.status == Status::Active));
    assert_eq!(s.mode, Mode::Live);
    assert_eq!(s.live_sel.as_deref(), Some(id.as_str()));
    // A row the index does not know cannot be opened.
    press(&mut s, KeyCode::Char('j'));
    press(&mut s, KeyCode::Enter);
    assert_eq!(s.mode, Mode::Live);
    assert_eq!(s.status.as_deref(), Some("cannot open zz"));
}

#[test]
fn o_on_a_remote_row_opens_with_the_host_set() {
    let mut s = state();
    s.set_live(
        vec![],
        vec![(
            "nobody@sab-air.invalid",
            remote_rows(),
            Instant::now(),
            true,
            None,
        )],
    );
    s.live_sel = Some("sab-air:b".into());
    // The row's host label is what the ledger matches on; this target's label differs, so no ssh is attempted.
    let open = handle_traces_key(&mut s, &KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE));
    assert!(matches!(
        &open,
        InputOutcome::Action(Action::TracesOpenClaude(r))
            if r.id == "sab-air:b" && r.host.as_deref() == Some("sab-air") && r.source == "pi" && r.status == Status::Active
    ));
    assert_eq!(s.mode, Mode::Live);
}

#[test]
fn l_enters_live_from_the_list() {
    let tmp = tempfile::tempdir().unwrap();
    let (_w, r) = idx(&tmp);
    let mut s = TracesModalState::open_with_hosts(Some(r), vec![]);
    assert_eq!(s.mode, Mode::List);
    press(&mut s, KeyCode::Char('L'));
    assert_eq!(s.mode, Mode::Live);
    assert!(s.live_inflight, "first fold starts at once");
    let end = Instant::now() + Duration::from_secs(10);
    while s.live_inflight && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
        assert!(s.poll_live_at(now_ms()), "Live repaints every tick");
    }
    s.fold_now(now_ms());
    assert!(s.live_rows.is_empty() && s.status.is_none());
}
