//! Mermaid diagram detection and interactive placement.
//!
//! The markdown renderer draws ` ```mermaid ` blocks inline as Unicode box-drawing art.
//! This module detects those blocks in an agent message via the generic [`CodeBlockSpan`](xai_grok_markdown::CodeBlockSpan) API.
//! It exposes each diagram's clean source so a full-fidelity PNG can be rendered on demand.
//! PNG rendering is lazy. The pager attaches interactions to the inline art; the plan viewer uses a separate control row.

use std::ops::Range;

use unicode_width::UnicodeWidthStr;
use xai_grok_markdown::MarkdownRenderView;

use crate::appearance::RenderMermaid;
use crate::scrollback::types::{BlockLine, BlockOutput};
use crate::theme::ThemeKind;

/// Fence info string identifying a Mermaid diagram.
pub const MERMAID_INFO: &str = "mermaid";

/// Subtle `◇ mermaid` marker: the leading (dim, non-clickable) label on the affordance row.
const MERMAID_LABEL: &str = "\u{25c7} mermaid";

/// Status hint shown in the affordance row while an on-click diagram render is in flight.
const MERMAID_RENDERING: &str = "rendering diagram\u{2026}";

/// Affordance-row button label: open the rendered PNG in the OS default app.
const AFFORDANCE_OPEN: &str = "[Open Image]";
const AFFORDANCE_OPEN_SVG: &str = "[Open SVG]";
/// Affordance-row button label: copy the rendered PNG's filesystem path.
const AFFORDANCE_COPY_PATH: &str = "[Copy Image Path]";
/// Affordance-row button label: copy the diagram's Mermaid source.
const AFFORDANCE_COPY_SOURCE: &str = "[Copy Source]";

/// Display-column gap between adjacent affordance-row buttons (and before the trailing status hint).
const AFFORDANCE_GAP: u16 = 3;

/// Width quantum (in display columns) for the cache key's width bucket.
/// Renders are reused across small resizes by bucketing the target width.
/// Only applies to [`MermaidRenderQuality::Terminal`]; the open tier ignores terminal width.
const MERMAID_WIDTH_BUCKET: u16 = 8;

/// Sentinel width-bucket for [`MermaidRenderQuality::Open`] (OS viewer / copy path).
/// Not derived from terminal columns, so open-tier PNGs never collide with terminal-budget renders of the same source+theme.
const OPEN_QUALITY_WIDTH_BUCKET: u16 = u16::MAX;

/// Quantize a target content-column count to the cache key's width bucket, so a sub-bucket resize maps to the same key (no re-render, no rescan).
fn width_bucket(target_width_cols: u16) -> u16 {
    target_width_cols / MERMAID_WIDTH_BUCKET
}

/// Output format and quality tier for a rendered Mermaid diagram.
/// `[Open Image]` / `[Copy Image Path]` use [`Open`] so the PNG is sharp in an OS image viewer.
/// A future terminal-budget path can use [`Terminal`] without sharing cache files with the open tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MermaidRenderQuality {
    /// Sized from the terminal content width (HiDPI oversample + modest caps).
    #[default]
    Terminal,
    /// Auto-scaled for OS viewers: prefer at least 2x the intrinsic SVG size and a minimum pixel width, with higher height/area headroom.
    Open,
    /// Standalone vector output for the OS viewer.
    Svg,
}

/// Content hash of a diagram source: the theme/width-independent component of a [`MermaidCacheKey`].
/// Matching a pending render against this rather than the full key keeps the `rendering…` hint tied to the diagram.
/// It stays tied even if the live theme/width changes mid-render.
pub(crate) fn hash_source(source: &str) -> [u8; 32] {
    *blake3::hash(source.as_bytes()).as_bytes()
}

/// A detected Mermaid block within a rendered agent message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MermaidBlock {
    /// The clean diagram source: the fence body with container markers (blockquote `>`, list indentation) stripped and CRLF normalized.
    /// Taken from [`CodeBlockSpan::body`](xai_grok_markdown::CodeBlockSpan::body).
    /// For a blockquoted or list-nested diagram this is the de-prefixed code, not the raw source slice.
    pub source: String,
    /// Range of pre-wrap rendered body lines this diagram occupies, as indices into [`MarkdownRenderView::lines`].
    /// Mirrors [`CodeBlockSpan::output_line_range`](xai_grok_markdown::CodeBlockSpan::output_line_range).
    pub prewrap_line_range: Range<usize>,
}

/// Whether a fence info string identifies a Mermaid diagram: its first whitespace-delimited token equals `mermaid` (case-insensitive).
/// ` ```mermaid `, ` ```Mermaid `, and ` ```mermaid theme=base ` all match while a code block in another language does not.
fn is_mermaid_info(info: &str) -> bool {
    info.split_whitespace()
        .next()
        .is_some_and(|token| token.eq_ignore_ascii_case(MERMAID_INFO))
}

/// The view's code-block spans that are Mermaid fences, in document order.
fn mermaid_spans<'a>(
    view: &'a MarkdownRenderView,
) -> impl Iterator<Item = &'a xai_grok_markdown::CodeBlockSpan> {
    view.code_blocks
        .iter()
        .filter(|span| is_mermaid_info(&span.info))
}

/// Filter a rendered view's code-block spans down to Mermaid fences.
/// Returns one [`MermaidBlock`] per closed ` ```mermaid ` fence, in document order, carrying the clean de-prefixed diagram source.
/// Allocates a `source` String per block; for the per-frame render path that only needs line positions use [`mermaid_block_ranges`] instead.
pub fn mermaid_blocks(view: &MarkdownRenderView) -> Vec<MermaidBlock> {
    mermaid_spans(view)
        .map(|span| MermaidBlock {
            source: span.body.clone(),
            prewrap_line_range: span.output_line_range.clone(),
        })
        .collect()
}

/// Pre-wrap line ranges of the view's Mermaid fences, in document order.
///
/// The allocation-free counterpart of [`mermaid_blocks`] for the render hot path (caption placement needs only line positions, never the source).
pub fn mermaid_block_ranges(view: &MarkdownRenderView) -> Vec<Range<usize>> {
    mermaid_spans(view)
        .map(|span| span.output_line_range.clone())
        .collect()
}

/// `GrokDay` is the only light theme. `Terminal` has no polarity of its own — a rendered diagram is a raster with a
/// baked background, so it takes the dark treatment that minimal mode already gets. It lives here (not in the
/// engine crate) so the always-compiled detection module stays independent of the optional `mermaid` feature.
pub fn theme_is_dark(theme: ThemeKind) -> bool {
    !matches!(theme, ThemeKind::GrokDay)
}

/// Cache key for a rendered diagram: content hash, theme, quality tier, and (for the terminal tier) bucketed width.
/// Keys the rendered-PNG cache. Theme, quality, and width are part of the key.
/// A theme switch, resize, or open-vs-terminal tier is then a lookup (usually a hit) or a fresh render, never a stale-color/size diagram.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MermaidCacheKey {
    /// `blake3` hash of the diagram source.
    pub source_hash: [u8; 32],
    /// Active theme (its surface color is baked into the rendered diagram).
    pub theme: ThemeKind,
    /// Target render width quantized to [`MERMAID_WIDTH_BUCKET`] columns for [`MermaidRenderQuality::Terminal`].
    /// [`OPEN_QUALITY_WIDTH_BUCKET`] for [`MermaidRenderQuality::Open`].
    pub width_bucket: u16,
    /// Terminal-budget vs OS-viewer quality tier.
    pub quality: MermaidRenderQuality,
}

impl MermaidCacheKey {
    /// Derive a cache key from a diagram's source, the active theme, target render width, and quality tier.
    /// Width is in display columns and ignored for [`MermaidRenderQuality::Open`].
    pub fn derive(
        source: &str,
        theme: ThemeKind,
        target_width_cols: u16,
        quality: MermaidRenderQuality,
    ) -> Self {
        let width_bucket = match quality {
            MermaidRenderQuality::Terminal => width_bucket(target_width_cols),
            MermaidRenderQuality::Open | MermaidRenderQuality::Svg => OPEN_QUALITY_WIDTH_BUCKET,
        };
        Self {
            source_hash: hash_source(source),
            theme,
            width_bucket,
            quality,
        }
    }

    /// Stable, filesystem-safe filename for this key's on-disk PNG.
    /// The name carries the content hash, theme, width bucket, quality tag, and render revision.
    /// The same diagram at the same theme/width/tier reuses one file and never leaks the source in the name.
    pub fn cache_filename(&self) -> String {
        use std::fmt::Write as _;
        let mut name = String::with_capacity(64 + 24);
        for byte in self.source_hash {
            let _ = write!(name, "{byte:02x}");
        }
        let (quality_tag, extension) = match self.quality {
            MermaidRenderQuality::Terminal => ("t", "png"),
            MermaidRenderQuality::Open => ("o", "png"),
            MermaidRenderQuality::Svg => ("s", "svg"),
        };
        let _ = write!(
            name,
            "-{}-{}-{}-r{RENDER_REVISION}.{extension}",
            self.theme as u8, self.width_bucket, quality_tag
        );
        name
    }
}

/// Render-pipeline revision baked into [`MermaidCacheKey::cache_filename`].
/// Bump whenever the renderer's output changes for the same source/theme/width/tier.
const RENDER_REVISION: u8 = 4;

/// Detected Mermaid diagrams for one agent message. A detection skeleton: it records detection results and exposes
/// each diagram's source, but never renders and tracks no per-diagram render state. Constructed once at message
/// construction/finish (never per streaming chunk), like the image/video references.
#[derive(Debug, Clone, Default)]
pub struct MermaidContent {
    blocks: Vec<MermaidBlock>,
}

impl MermaidContent {
    /// Detect Mermaid blocks in a finished render view.
    pub fn from_view(view: &MarkdownRenderView) -> Self {
        Self {
            blocks: mermaid_blocks(view),
        }
    }

    /// Whether the message contains any Mermaid diagrams.
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Number of detected diagrams.
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Diagram source at `idx`, if it exists.
    pub fn source(&self, idx: usize) -> Option<&str> {
        self.blocks.get(idx).map(|b| b.source.as_str())
    }
}

/// How a detected Mermaid block's affordance row is presented.
/// The diagram itself is always drawn inline as Unicode art by the markdown renderer.
/// The rendered PNG opens externally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MermaidDisplay {
    /// The inline diagram art alone (`render_mermaid = off`).
    SourceOnly,
    /// Interactive diagrams (`auto`/`on`).
    Affordances,
}

/// The text diagrams and their hit areas do not require terminal graphics support.
pub fn mermaid_display(setting: RenderMermaid) -> MermaidDisplay {
    match setting {
        RenderMermaid::Off => MermaidDisplay::SourceOnly,
        RenderMermaid::Auto | RenderMermaid::On => MermaidDisplay::Affordances,
    }
}

/// Static scrollback commits leave diagram art selectable without adding TUI interactions.
pub fn mermaid_display_static(setting: RenderMermaid, static_commit: bool) -> MermaidDisplay {
    if static_commit {
        MermaidDisplay::SourceOnly
    } else {
        mermaid_display(setting)
    }
}

/// Which click action an affordance-row button triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AffordanceKind {
    /// Render the diagram (if not already cached) at the live theme/width, then open the resulting PNG in the OS default app.
    Open,
    /// Render and open the diagram as an SVG.
    OpenSvg,
    /// Render the diagram (if not already cached), then copy the PNG's path.
    CopyPath,
    /// Copy the diagram's Mermaid source (no render needed).
    CopySource,
}

/// One button in a diagram's affordance row, with its start column so the painted label and the click hit-rect can't drift.
/// Every button is always clickable; `[Open]`/`[Copy path]` render lazily on click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AffordanceButton {
    /// Display label, e.g. `[Open]`.
    pub label: &'static str,
    /// The click action this button triggers.
    pub kind: AffordanceKind,
    /// Start column, in display cells from the affordance row's left edge.
    pub col: u16,
}

/// The full affordance-row layout: label, four buttons and trailing status hint.
/// The painter and the click hit-rects draw from one source of truth and can't drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AffordanceRow {
    /// `(start_col, text)` of the leading dim, non-clickable `◇ mermaid` label.
    pub label: (u16, &'static str),
    /// Image, SVG, image path and source buttons, left-to-right.
    pub buttons: [AffordanceButton; 4],
    /// `(start_col, text)` of the trailing `rendering…` hint, present only while an on-click render for this diagram is in flight.
    pub status: Option<(u16, &'static str)>,
}

/// The four buttons laid out left-to-right after the leading label.
fn affordance_buttons(start_col: u16) -> [AffordanceButton; 4] {
    let specs = [
        (AFFORDANCE_OPEN, AffordanceKind::Open),
        (AFFORDANCE_OPEN_SVG, AffordanceKind::OpenSvg),
        (AFFORDANCE_COPY_PATH, AffordanceKind::CopyPath),
        (AFFORDANCE_COPY_SOURCE, AffordanceKind::CopySource),
    ];
    let mut col = start_col;
    specs.map(|(label, kind)| {
        let button = AffordanceButton { label, kind, col };
        col += UnicodeWidthStr::width(label) as u16 + AFFORDANCE_GAP;
        button
    })
}

/// The whole affordance-row layout for a diagram.
/// The leading label, four buttons and the optional `rendering…` hint.
/// One source of truth shared by the painter and hit-testing, so the painted columns and click hit-rects align.
pub(crate) fn affordance_row(rendering: bool) -> AffordanceRow {
    let buttons_start = UnicodeWidthStr::width(MERMAID_LABEL) as u16 + AFFORDANCE_GAP;
    let buttons = affordance_buttons(buttons_start);
    let status = rendering.then(|| buttons.last()).flatten().map(|last| {
        let after = last.col + UnicodeWidthStr::width(last.label) as u16 + AFFORDANCE_GAP;
        (after, MERMAID_RENDERING)
    });
    AffordanceRow {
        label: (0, MERMAID_LABEL),
        buttons,
        status,
    }
}

/// A diagram's clickable art, anchored to the block's post-wrap rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramAffordance {
    pub rows: Range<usize>,
    pub width: u16,
    pub source: String,
}

/// Map pre-wrap diagram ranges to visible art without reserving any extra rows.
pub(crate) fn diagram_art(
    output: &BlockOutput,
    prewrap_ranges: &[Range<usize>],
    mut source_for: impl FnMut(usize) -> String,
) -> Vec<DiagramAffordance> {
    let prewrap = crate::scrollback::types::prewrap_index_per_row(&output.lines);
    prewrap_ranges.iter().enumerate().filter_map(|(idx, range)| {
        let start = prewrap.partition_point(|row| *row < range.start);
        let end = prewrap.partition_point(|row| *row < range.end);
        let width = output.lines.get(start..end)?.iter()
            .map(|line| line.content.width()).max()?.min(u16::MAX as usize) as u16;
        let source = source_for(idx);
        (width > 0 && !source.is_empty()).then_some(DiagramAffordance {
            rows: start..end, width, source,
        })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::get_syntect;
    use crate::theme::md_style;
    use xai_grok_markdown::StreamingMarkdownRenderer;

    /// Render markdown to a view and collect the detected mermaid blocks.
    fn detect(src: &str, pretty: bool) -> Vec<MermaidBlock> {
        let mut renderer = StreamingMarkdownRenderer::new(md_style::style(), pretty);
        renderer.push(src);
        let view = renderer.finish(Some(get_syntect()));
        mermaid_blocks(&view)
    }

    #[test]
    fn detects_mermaid_and_ignores_other_fences() {
        let src =
            "intro\n\n```rust\nfn a() {}\n```\n\n```mermaid\nflowchart TD\n  A --> B\n```\n\nbye\n";
        for pretty in [true, false] {
            let blocks = detect(src, pretty);
            assert_eq!(blocks.len(), 1, "pretty={pretty}");
            let Some(block) = blocks.first() else {
                panic!("expected one mermaid block");
            };
            // `source` is the clean fence body (trailing newline included).
            assert_eq!(block.source, "flowchart TD\n  A --> B\n");
            assert!(!block.prewrap_line_range.is_empty());
        }
    }

    #[test]
    fn detects_multiple_mermaid_blocks_in_order() {
        let src = "```mermaid\nA-->B\n```\n\ntext\n\n```mermaid\nC-->D\n```\n";
        let blocks = detect(src, true);
        assert_eq!(blocks.len(), 2);
        let [b0, b1] = blocks.as_slice() else {
            panic!("expected two mermaid blocks: {blocks:?}");
        };
        assert_eq!(b0.source, "A-->B\n");
        assert_eq!(b1.source, "C-->D\n");
        assert!(b0.prewrap_line_range.end <= b1.prewrap_line_range.start);
    }

    #[test]
    fn detect_blockquote_fence_yields_clean_source() {
        // The blockquote case: the closing fence is "> ```" and the source must come out de-prefixed (no leaked "> "/"│ "), in both modes
        let src = "> ```mermaid\n> flowchart TD\n>   A --> B\n> ```\n";
        for pretty in [true, false] {
            let blocks = detect(src, pretty);
            assert_eq!(blocks.len(), 1, "pretty={pretty}");
            assert_eq!(
                blocks.first().map(|b| b.source.as_str()),
                Some("flowchart TD\n  A --> B\n"),
                "pretty={pretty}"
            );
        }
    }

    #[test]
    fn detect_list_nested_fence_yields_clean_source() {
        let src = "- item\n  ```mermaid\n  flowchart TD\n    A --> B\n  ```\n";
        for pretty in [true, false] {
            let blocks = detect(src, pretty);
            assert_eq!(blocks.len(), 1, "pretty={pretty}");
            assert_eq!(
                blocks.first().map(|b| b.source.as_str()),
                Some("flowchart TD\n  A --> B\n"),
                "pretty={pretty}"
            );
        }
    }

    #[test]
    fn detect_matches_info_first_token_case_insensitively() {
        // `mermaid theme=base`, `Mermaid` and `MERMAID` all detect; a different first token does not
        for info in ["mermaid theme=base", "Mermaid", "MERMAID"] {
            let src = format!("```{info}\nA-->B\n```\n");
            assert_eq!(detect(&src, true).len(), 1, "info={info:?}");
        }
        assert!(detect("```mermaidx\nA-->B\n```\n", true).is_empty());
        assert!(detect("```rust\nlet a = 1;\n```\n", true).is_empty());
    }

    #[test]
    fn block_ranges_match_block_spans() {
        let mut renderer = StreamingMarkdownRenderer::new(md_style::style(), true);
        renderer.push("```mermaid\nA-->B\n```\n\ntext\n\n```mermaid\nC-->D\n```\n");
        let view = renderer.finish(Some(get_syntect()));
        let from_blocks: Vec<Range<usize>> = mermaid_blocks(&view)
            .into_iter()
            .map(|b| b.prewrap_line_range)
            .collect();
        assert_eq!(mermaid_block_ranges(&view), from_blocks);
    }

    #[test]
    fn no_blocks_for_non_mermaid_or_empty() {
        assert!(detect("just prose, no fences\n", true).is_empty());
        assert!(detect("```python\nprint(1)\n```\n", true).is_empty());
    }

    #[test]
    fn open_fence_during_stream_is_not_detected() {
        // Detection is meaningful only on a closed fence; an unterminated fence in the streamed tail yields no block until it closes
        let mut renderer = StreamingMarkdownRenderer::new(md_style::style(), true);
        renderer.push_and_render("```mermaid\nflowchart TD\n", Some(get_syntect()));
        assert!(mermaid_blocks(&renderer.view()).is_empty());
        renderer.push_and_render("A --> B\n```\n", Some(get_syntect()));
        let view = renderer.finish(Some(get_syntect()));
        assert_eq!(mermaid_blocks(&view).len(), 1);
    }

    #[test]
    fn cache_key_sensitivity() {
        let dark = MermaidCacheKey::derive(
            "flowchart TD\nA-->B",
            ThemeKind::GrokNight,
            80,
            MermaidRenderQuality::Terminal,
        );
        // Same inputs give the same key
        assert_eq!(
            dark,
            MermaidCacheKey::derive(
                "flowchart TD\nA-->B",
                ThemeKind::GrokNight,
                80,
                MermaidRenderQuality::Terminal,
            )
        );
        // A source change gives a different key
        assert_ne!(
            dark,
            MermaidCacheKey::derive(
                "flowchart TD\nA-->C",
                ThemeKind::GrokNight,
                80,
                MermaidRenderQuality::Terminal,
            )
        );
        // A theme change gives a different key
        assert_ne!(
            dark,
            MermaidCacheKey::derive(
                "flowchart TD\nA-->B",
                ThemeKind::GrokDay,
                80,
                MermaidRenderQuality::Terminal,
            )
        );
        // A width change beyond the bucket gives a different key
        assert_ne!(
            dark,
            MermaidCacheKey::derive(
                "flowchart TD\nA-->B",
                ThemeKind::GrokNight,
                160,
                MermaidRenderQuality::Terminal,
            )
        );
        // A quality tier change gives a different key (and filename)
        let open = MermaidCacheKey::derive(
            "flowchart TD\nA-->B",
            ThemeKind::GrokNight,
            80,
            MermaidRenderQuality::Open,
        );
        assert_ne!(dark, open);
        assert_ne!(dark.cache_filename(), open.cache_filename());
        // Open tier ignores terminal width.
        assert_eq!(
            open,
            MermaidCacheKey::derive(
                "flowchart TD\nA-->B",
                ThemeKind::GrokNight,
                999,
                MermaidRenderQuality::Open,
            )
        );
    }

    #[test]
    fn cache_key_width_bucketing() {
        // Widths within the same bucket collapse to one key.
        let a = MermaidCacheKey::derive(
            "x",
            ThemeKind::GrokNight,
            80,
            MermaidRenderQuality::Terminal,
        );
        let b = MermaidCacheKey::derive(
            "x",
            ThemeKind::GrokNight,
            80 + MERMAID_WIDTH_BUCKET - 1,
            MermaidRenderQuality::Terminal,
        );
        assert_eq!(a, b);
        let c = MermaidCacheKey::derive(
            "x",
            ThemeKind::GrokNight,
            80 + MERMAID_WIDTH_BUCKET,
            MermaidRenderQuality::Terminal,
        );
        assert_ne!(a, c);
    }

    #[test]
    fn cache_key_usable_in_hash_set() {
        // The derived `Hash` must round-trip through a `HashSet` (PNG cache).
        use std::collections::HashSet;
        let mut set = HashSet::new();
        let key = MermaidCacheKey::derive(
            "A-->B\n",
            ThemeKind::GrokNight,
            80,
            MermaidRenderQuality::Terminal,
        );
        set.insert(key.clone());
        assert!(set.contains(&key));
        assert!(!set.contains(&MermaidCacheKey::derive(
            "A-->B\n",
            ThemeKind::GrokDay,
            80,
            MermaidRenderQuality::Terminal,
        )));
    }

    #[test]
    fn mermaid_content_skeleton_detects_source_without_render_state() {
        let mut renderer = StreamingMarkdownRenderer::new(md_style::style(), true);
        renderer.push("```mermaid\nA-->B\n```\n");
        let view = renderer.finish(Some(get_syntect()));
        let content = MermaidContent::from_view(&view);
        assert_eq!(content.len(), 1);
        assert!(!content.is_empty());
        // The skeleton only exposes the clean source (what the lazy click path renders); there is no per-diagram render state to track
        assert_eq!(content.source(0), Some("A-->B\n"));
        assert_eq!(content.source(1), None);
    }

    #[test]
    fn display_selection_matrix() {
        // Off: inline art only; Auto/On: inline art and the clickable affordance row (the engine is always compiled in; no capability input)
        assert_eq!(
            mermaid_display(RenderMermaid::Off),
            MermaidDisplay::SourceOnly
        );
        for setting in [RenderMermaid::Auto, RenderMermaid::On] {
            assert_eq!(
                mermaid_display(setting),
                MermaidDisplay::Affordances,
                "setting={setting:?}",
            );
        }
    }

    #[test]
    fn static_commit_forces_source_only() {
        // Minimal (static commit) suppresses the affordance row for every setting; non-static keeps the normal per-setting behavior
        for setting in [RenderMermaid::Off, RenderMermaid::Auto, RenderMermaid::On] {
            assert_eq!(
                mermaid_display_static(setting, true),
                MermaidDisplay::SourceOnly,
                "static_commit must force SourceOnly (setting={setting:?})",
            );
            assert_eq!(
                mermaid_display_static(setting, false),
                mermaid_display(setting),
                "non-static must match mermaid_display (setting={setting:?})",
            );
        }
    }

    #[test]
    fn affordance_buttons_start_after_the_label_with_a_fixed_gap() {
        // Buttons are laid out from `start_col` (which leaves room for the leading `◇ mermaid` label) with a fixed inter-button gap
        // Every button is clickable (no per-button enable flag)
        let start = UnicodeWidthStr::width(MERMAID_LABEL) as u16 + AFFORDANCE_GAP;
        let buttons = affordance_buttons(start);
        assert_eq!(
            buttons.map(|b| (b.label, b.kind)),
            [
                ("[Open Image]", AffordanceKind::Open),
                ("[Open SVG]", AffordanceKind::OpenSvg),
                ("[Copy Image Path]", AffordanceKind::CopyPath),
                ("[Copy Source]", AffordanceKind::CopySource),
            ],
        );
        assert_eq!(buttons[0].col, start);
        for win in buttons.windows(2) {
            let [prev, next] = win else {
                panic!("windows(2): {win:?}");
            };
            let prev_end = prev.col + UnicodeWidthStr::width(prev.label) as u16;
            assert_eq!(next.col, prev_end + AFFORDANCE_GAP, "fixed gap: {win:?}");
        }
    }

    #[test]
    fn affordance_row_has_label_and_shows_status_only_while_rendering() {
        // Display widths: `◇ mermaid` (9) + gap (3), so buttons start at col 12
        // Buttons have a 3-column gap between them.
        let start = UnicodeWidthStr::width(MERMAID_LABEL) as u16 + AFFORDANCE_GAP;
        let idle = affordance_row(false);
        assert_eq!(idle.label, (0, MERMAID_LABEL));
        assert_eq!(
            idle.buttons.map(|b| b.col),
            [start, start + 15, start + 28, start + 48]
        );
        assert_eq!(
            idle.buttons.map(|b| b.label),
            [
                "[Open Image]",
                "[Open SVG]",
                "[Copy Image Path]",
                "[Copy Source]"
            ],
        );
        assert_eq!(idle.status, None, "no status unless a render is in flight");

        // While rendering, the `rendering…` hint sits after the last button plus a gap; the label and button columns are unchanged
        let busy = affordance_row(true);
        let last = busy.buttons[3];
        let after = last.col + UnicodeWidthStr::width(last.label) as u16 + AFFORDANCE_GAP;
        assert_eq!(busy.status, Some((after, MERMAID_RENDERING)));
        assert_eq!(busy.label, idle.label);
        assert_eq!(busy.buttons, idle.buttons);
    }

    /// Build a `BlockOutput` whose joiners describe the given pre-wrap to row layout.
    /// `wraps[i]` is the number of post-wrap rows pre-wrap line `i` occupies (at least 1).
    fn output_with_wraps(wraps: &[usize]) -> BlockOutput {
        let mut lines = Vec::new();
        for (pre, &rows) in wraps.iter().enumerate() {
            for row in 0..rows {
                let joiner = if row == 0 { None } else { Some(String::new()) };
                lines.push(BlockLine::text(format!("pre{pre}-row{row}")).with_joiner(joiner));
            }
        }
        BlockOutput { lines }
    }

    // -- theme mapping and cache filename -------------------------------------

    #[test]
    fn theme_is_dark_maps_grokday_to_light_only() {
        assert!(
            !theme_is_dark(ThemeKind::GrokDay),
            "GrokDay is the light theme"
        );
        for dark in [
            ThemeKind::GrokNight,
            ThemeKind::TokyoNight,
            ThemeKind::RosePineMoon,
            ThemeKind::OscuraMidnight,
            ThemeKind::KansoMist,
            ThemeKind::KanagawaWave,
            ThemeKind::Kanagawa,
            ThemeKind::JetBrainsIslandsDark,
            ThemeKind::NightOwl,
            ThemeKind::OneDarkPro,
            ThemeKind::NstlgyDark,
            ThemeKind::SeveranceDark,
            ThemeKind::QuasiMonochromeDark,
        ] {
            assert!(theme_is_dark(dark), "{dark:?} should be dark");
        }
    }

    #[test]
    fn cache_filename_is_stable_and_keyed() {
        let a = MermaidCacheKey::derive(
            "flowchart TD\nA-->B",
            ThemeKind::GrokNight,
            80,
            MermaidRenderQuality::Terminal,
        );
        // Deterministic, ends in .png, and carries the hex hash, theme, and bucket fields
        assert_eq!(a.cache_filename(), a.cache_filename());
        assert!(a.cache_filename().ends_with(".png"));
        assert!(
            a.cache_filename()
                .ends_with(&format!("-r{RENDER_REVISION}.png")),
            "filename must carry the render revision: {}",
            a.cache_filename()
        );
        // A different theme / source / width gives a different filename
        let b = MermaidCacheKey::derive(
            "flowchart TD\nA-->B",
            ThemeKind::GrokDay,
            80,
            MermaidRenderQuality::Terminal,
        );
        assert_ne!(a.cache_filename(), b.cache_filename());
        let c = MermaidCacheKey::derive(
            "flowchart TD\nA-->C",
            ThemeKind::GrokNight,
            80,
            MermaidRenderQuality::Terminal,
        );
        assert_ne!(a.cache_filename(), c.cache_filename());
        let open = MermaidCacheKey::derive(
            "flowchart TD\nA-->B",
            ThemeKind::GrokNight,
            80,
            MermaidRenderQuality::Open,
        );
        assert_ne!(a.cache_filename(), open.cache_filename());
        let svg = MermaidCacheKey::derive(
            "flowchart TD\nA-->B",
            ThemeKind::GrokNight,
            240,
            MermaidRenderQuality::Svg,
        );
        assert_ne!(open.cache_filename(), svg.cache_filename());
        assert!(svg.cache_filename().ends_with(".svg"));
        // No raw source in the name (only the hash).
        assert!(!a.cache_filename().contains("flowchart"));
    }

    #[test]
    fn diagram_art_tracks_wrapped_rows_without_adding_a_caption() {
        let out = output_with_wraps(&[1, 2, 1, 1]);
        let art = diagram_art(&out, &[1..2, 3..4], |idx| ["A-->B\n", "C-->D\n"][idx].to_string());
        assert_eq!(out.lines.len(), 5);
        assert_eq!(art.len(), 2);
        assert_eq!(art[0].rows, 1..3);
        assert_eq!(art[0].source, "A-->B\n");
        assert_eq!(art[1].rows, 4..5);
        assert_eq!(art[1].source, "C-->D\n");
    }
}
