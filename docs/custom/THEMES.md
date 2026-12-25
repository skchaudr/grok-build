# Zed theme ports

Thirty-eight Zed themes. Batch 1 (12): `kanso-mist` (Kanso Mist, Borderless + No italics), `kanagawa-wave`, `kanagawa`, `jetbrains-islands-dark`, `night-owl` (No Italics), `one-dark-pro`, `nstlgy-dark`, `severance-dark`, `quasi-monochrome-dark`, and light `jetbrains-islands-light`, `monosami-light`, `monosami-ink-light`. Batch 2 (10): dark `dracula`, `ayu-darker`, `fleet-dark`, `carbonfox`, `kanagawa-dragon`, `kanso-ink`; light `fleet-light`, `dayfox`, `kanagawa-lotus`, `kanso-pearl`. Batch 3 (16): dark `nord`, `catppuccin-mocha`, `nightfox`, `terafox`, `tokyo-night-dark`, `serendipity-sunset`, `vercel-dark`, `0x96f`, `ayu-glass-mirage`, `dark-glass`; light `nord-light`, `catppuccin-latte`, `rosepine-dawn`, `tokyo-night-light`, `serendipity-morning`, `v0-light`. Select with `/theme kanso-mist` or `[ui] theme = "kanso-mist"`. All need truecolor.

Generated, not hand-written: `scripts/themes/zed_port.py <zed-extensions-installed-dir> <repo-root>` writes `crates/codegen/xai-grok-pager-render/src/theme/zed_ports.rs` and `assets/<slug>.tmTheme`. Source JSON is not vendored; the `PORTS` paths are relative to `~/Library/Application Support/Zed/extensions/installed/`. Hand-picked values live in the script (`MD_QUOTE`, `BG_VISUAL_OVERRIDE`), never in the generated file. Sparse themes missing a UI or syntax key fall back through `UI_FALLBACKS` / `SYNTAX_FALLBACKS` in the script. Translucent Zed colors are composited over the base; alpha-0 colors are skipped in fallback chains.

The base is `editor.background` with its alpha dropped. A blurred theme that clears the editor (alpha 0) and tints the window instead gives its window `background`. Ports are always opaque; see-through is the glass switch below.

## Repeated and missing colours

Zed themes reuse one colour for several jobs, or leave a job out. After the mapping below, `enrich` walks groups of jobs that must differ (`DISTINCT`: surfaces, greys, accents, headings, markdown, borders, diff bands). The first job in a group keeps the source colour. Each repeat takes another token of the same theme (`ALTERNATES`), then a blend of the theme's colours (`BLENDS`, which starts from the ones in `theme/pi/map.rs`), or for surfaces a brightness step off the base. Colours the source sets apart stay unless they fail a contrast floor.

`check` then tests every port. When one breaks a rule the script exits with an error and writes nothing:

| Rule | Limit |
|---|---|
| Body, secondary, markdown and quote text on the page; body text on every surface, the selection and the diff bands | 4.5:1 |
| Accents, headings, code, links, greys (not the dimmest); diff text on its band; paste text | 3:1 |
| Dimmest grey, line numbers, focused prompt outline | 2:1 |
| Selection against the page and the message band | 1.25:1 |
| Quote text against body, code, link and muted text | RGB distance 60 |
| Any two colours in one `DISTINCT` group | RGB distance over 4 |

## UI mapping (Grok field ← Zed key, first visible wins)

This is the starting point; the step above then replaces repeats and lifts what is too faint.

| Grok | Zed |
|---|---|
| bg_base | editor.background → background (when the editor is clear) |
| bg_light (user block) | editor.active_line.background → element.hover (first that differs from bg) |
| bg_dark, md_code_bg, paste_bg | elevated_surface → surface → panel → active_line → element.hover (first that differs from bg) |
| bg_highlight / bg_hover | element.selected / element.hover |
| bg_visual | players[0].selection |
| text_primary / text_secondary, md_text, accent_user | text / editor.foreground |
| gray_dim / gray / gray_bright | text.placeholder / syntax.comment / text.muted |
| accent_assistant, accent_thinking, accent_running | syntax.keyword |
| accent_system, accent_skill / error / success / warning | info / error / success / warning |
| accent_tool, paste_fg, md_task_unchecked | text.muted |
| command / running / accent_verify | terminal.ansi.yellow / cyan / magenta |
| path | syntax.boolean → syntax.constant |
| fuzzy_accent | text.accent |
| accent_plan | modified |
| accent_remember, md_task_checked, diff_insert_fg | created |
| diff_delete_fg | deleted |
| diff_*_bg | created/deleted.background if both present, distinct from each other and from bg; otherwise both are 22% mix of their fg into bg |
| diff_equal_fg / diff_gutter_fg | syntax.comment / editor.line_number |
| selection_border / hover_border / prompt_border / prompt_border_active | border.selected / border.variant / border / border.focused; Borderless (alpha 0) falls back to element.selected / element.hover |
| accent_model | syntax.type |
| scrollbar_bg / scrollbar_fg | scrollbar.track.background / scrollbar.thumb.background |
| md_heading_h1..h4 / h5 / h6 | syntax.title / text.muted / syntax.comment |
| md_code | syntax.text.literal → string |
| link_fg | syntax.link_text → link_uri |

Deviation: h1–h5 are always bold (italic too if Zed's `title` is italic). Grok drops the `#` markers Zed shows, so regular-weight headings would be indistinguishable from body text.

## Syntax (`.tmTheme`)

Each Zed `syntax.<key>` becomes one TextMate rule (colour, lifted to 3:1 on the base when fainter, `bold` if weight ≥ 700, `italic` if `font_style: italic`). The key→scope table is `SYNTAX_SCOPES` in the script, e.g. `keyword` → `keyword, storage.type, storage.modifier`; `function` → `entity.name.function, support.function, …`; `type` → `entity.name.type, support.type, …`; `property` → `variable.other.property, meta.object-literal.key, …`. Globals: background/foreground/caret/selection/lineHighlight from editor + players[0]. `markup.inserted/deleted/changed` ← created/deleted/modified.

Limits: Zed highlights via tree-sitter captures; syntect uses TextMate scopes, so grammars that don't emit a matching scope fall back to foreground.

## Glass

`[ui] glass = true`, the **Glass background** row in `/settings`, or `/glass`. Off by default. It works with every theme that has a background of its own, Pi themes included, and changes nothing in minimal mode, `terminal` or `pi:transparent`, which already use the terminal's background. The terminal itself must be set to transparent or blurred.

`theme/glass.rs` applies it as the last step of `Theme::current()`: `bg_base`, `bg_terminal` and `scrollbar_bg` become `Color::Reset`; everything else keeps the theme's colour. When writing code:

- Paint a page background with `theme.bg_base`. For contrast, blending or ink on a filled chip use `theme.canvas()`, which is still the theme's real colour.
- `blend_color`, `blend_area`, `recede_area` and `dim_area` already read a `Reset` base as the canvas.
- A popup opens `let _solid = glass::solid_scope();` (`Theme::current()` is then opaque until it drops) and calls `.solid()` on a theme it was handed. `ShortcutsBar::render_on_page` is the way back to the page inside such a scope.
- Screens that fill the window (agent runs, workflows, traces) are pages, so they are see-through; their own popups are not.

## Pi themes in the picker

`theme/pi/curated.rs` names the 22 Pi themes the picker opens with, next to any theme loaded from a file and the one in use. The **All Pi themes** row, or typing, lists the rest. `/theme pi:<name>` finds every one.

## Sources

Colour values come from these Zed extensions (the Zed extension registry requires an OSI licence): Kanso, webhooked/kanso-zed; Kanagawa, ethangilmore/zed-kanagawa; JetBrains, artemevsevev/zed-theme-jetbrains. Batch 2 comes from the installed extensions `dracula`, `ayu-darker`, `fleet-themes`, `nvim-nightfox`, `kanso`, `kanagawa-themes`. Batch 3 comes from `nord`, `catppuccin-blur`, `nvim-nightfox`, `tokyo-night-dark`, `tokyo-night`, `serendipity`, `vercel-theme`, `0x96f`, `ayu-themes-glass`, `glass-theme`, `rose-pine-theme` and `v0-theme`. The licences of batches 2 and 3 are unchecked.
