#!/usr/bin/env python3
"""Port Zed themes to Grok Build: emits theme/zed_ports.rs and assets/<slug>.tmTheme.

Usage: zed_port.py <zed-extensions-installed-dir> <repo-root>
The Zed JSON is not vendored; read it from an install, e.g.
~/Library/Application Support/Zed/extensions/installed (paths in PORTS are relative to it).
Mapping is documented in docs/custom/THEMES.md; keep the two in sync.

A Zed theme often reuses one colour for several jobs, or leaves a job out. `enrich` gives every repeated or
missing job its own colour, made from the theme's other colours. `check` then stops the script, writing nothing,
when a port breaks a contrast or distinctness rule.
"""
import json
import pathlib
import re
import subprocess
import sys

# (slug, rust fn, Zed file relative to the extensions dir, Zed theme name)
PORTS = [
    ("kanso-mist", "kanso_mist", "kanso/themes/kanso.json", "Kanso Mist (Borderless + No italics)"),
    ("kanagawa-wave", "kanagawa_wave", "kanagawa-themes/themes/Kanagawa.json", "Kanagawa Wave"),
    ("kanagawa", "kanagawa", "kanagawa-themes/themes/Kanagawa.json", "Kanagawa"),
    ("jetbrains-islands-dark", "jetbrains_islands_dark",
     "jetbrains-themes/themes/jetbrains-islands-dark.json", "JetBrains Islands Dark"),
    ("night-owl", "night_owl", "night-owlz/themes/NightOwl.json", "Night Owl No Italics"),
    ("one-dark-pro", "one_dark_pro", "one-dark-pro/themes/one-dark.json", "One Dark Pro"),
    ("nstlgy-dark", "nstlgy_dark", "nstlgy-dark/themes/nstlgy-dark.json", "Nstlgy Dark"),
    ("severance-dark", "severance_dark", "severance-theme/themes/severance.json", "Severance Dark"),
    ("quasi-monochrome-dark", "quasi_monochrome_dark", "quasi-monochrome/themes/quasi-monochrome.json", "Quasi Monochrome Dark"),
    ("jetbrains-islands-light", "jetbrains_islands_light",
     "jetbrains-themes/themes/jetbrains-islands-light.json", "JetBrains Islands Light"),
    ("monosami-light", "monosami_light", "monosami/themes/monosami.json", "Monosami Light"),
    ("monosami-ink-light", "monosami_ink_light", "monosami/themes/monosami.json", "Monosami Ink Light"),
    # Batch 2 (2026-11-13): more Zed themes from the installed extensions.
    ("dracula", "dracula", "dracula/themes/dracula.json", "Dracula"),
    ("ayu-darker", "ayu_darker", "ayu-darker/themes/ayu-darker.json", "Ayu Darker"),
    ("fleet-dark", "fleet_dark", "fleet-themes/themes/fleet.json", "Fleet Dark"),
    ("carbonfox", "carbonfox", "nvim-nightfox/themes/nvim-nightfox.json", "Carbonfox - opaque"),
    ("kanagawa-dragon", "kanagawa_dragon", "kanagawa-themes/themes/Kanagawa.json", "Kanagawa Dragon"),
    ("kanso-ink", "kanso_ink", "kanso/themes/kanso.json", "Kanso Ink (Borderless + No italics)"),
    ("fleet-light", "fleet_light", "fleet-themes/themes/fleet.json", "Fleet Light"),
    ("dayfox", "dayfox", "nvim-nightfox/themes/nvim-nightfox.json", "Dayfox - opaque"),
    ("kanagawa-lotus", "kanagawa_lotus", "kanagawa-themes/themes/Kanagawa.json", "Kanagawa Lotus"),
    ("kanso-pearl", "kanso_pearl", "kanso/themes/kanso.json", "Kanso Pearl (Borderless + No italics)"),
    # Batch 3 (2026-12-25): dark, then light. Blurred sources get an opaque base; see Port.__init__.
    ("nord", "nord", "nord/themes/nord.json", "Nord Dark"),
    ("catppuccin-mocha", "catppuccin_mocha", "catppuccin-blur/themes/catppuccin-blur.json", "Catppuccin Mocha (Blur)"),
    ("nightfox", "nightfox", "nvim-nightfox/themes/nvim-nightfox.json", "Nightfox - opaque"),
    ("terafox", "terafox", "nvim-nightfox/themes/nvim-nightfox.json", "Terafox - opaque"),
    ("tokyo-night-dark", "tokyo_night_dark", "tokyo-night-dark/themes/tokyo-night-dark.json", "Tokyo Night Dark"),
    ("serendipity-sunset", "serendipity_sunset", "serendipity/themes/serendipity.json", "Serendipity Sunset"),
    ("vercel-dark", "vercel_dark", "vercel-theme/themes/vercel-theme.json", "Vercel Dark"),
    ("0x96f", "x96f", "0x96f/themes/0x96f-theme.json", "0x96f Theme"),
    ("ayu-glass-mirage", "ayu_glass_mirage", "ayu-themes-glass/themes/ayu-glass.json", "Ayu Glass Mirage"),
    ("dark-glass", "dark_glass", "glass-theme/themes/glass.json", "Dark Glass"),
    ("nord-light", "nord_light", "nord/themes/nord.json", "Nord Light"),
    ("catppuccin-latte", "catppuccin_latte", "catppuccin-blur/themes/catppuccin-blur.json", "Catppuccin Latte (Blur)"),
    ("rosepine-dawn", "rosepine_dawn", "rose-pine-theme/themes/rose-pine-dawn.json", "Rosé Pine Dawn"),
    ("tokyo-night-light", "tokyo_night_light", "tokyo-night/themes/tokyo-night.json", "Tokyo Night Light"),
    ("serendipity-morning", "serendipity_morning", "serendipity/themes/serendipity.json", "Serendipity Morning"),
    ("v0-light", "v0_light", "v0-theme/themes/v0.json", "v0-light"),
]

# Zed syntax key -> TextMate scopes. Later rows win ties (syntect: more specific selector wins).
SYNTAX_SCOPES = [
    ("variable", "variable, variable.other"),
    ("punctuation", "punctuation"),
    ("punctuation.bracket", "punctuation.section, punctuation.definition.block, meta.brace"),
    ("punctuation.delimiter", "punctuation.separator, punctuation.terminator, punctuation.accessor"),
    ("punctuation.special", "punctuation.definition.template-expression, punctuation.section.embedded"),
    ("punctuation.list_marker", "punctuation.definition.list.begin, punctuation.definition.list_item"),
    ("comment", "comment, punctuation.definition.comment"),
    ("comment.doc", "comment.block.documentation, comment.line.documentation"),
    ("string", "string, punctuation.definition.string"),
    ("string.escape", "constant.character.escape"),
    ("string.regex", "string.regexp"),
    ("string.special", "string.other, string.interpolated"),
    ("string.special.symbol", "constant.other.symbol"),
    ("number", "constant.numeric"),
    ("constant", "constant, variable.other.constant, support.constant"),
    ("boolean", "constant.language, constant.language.boolean"),
    ("keyword", "keyword, keyword.control, storage.type, storage.modifier"),
    ("operator", "keyword.operator"),
    ("operator.controlFlow", "keyword.control.flow, keyword.control.return"),
    ("function", "entity.name.function, support.function, variable.function, meta.function-call"),
    ("function.definition", "meta.definition.function entity.name.function, entity.name.function.definition"),
    ("function.special", "support.function.macro, entity.name.function.macro"),
    ("constructor", "entity.name.function.constructor, variable.function.constructor"),
    ("type", "entity.name.type, entity.name.class, support.type, support.class, entity.other.inherited-class"),
    ("type.builtin", "support.type.primitive, storage.type.primitive, storage.type.numeric, storage.type.boolean"),
    ("type.interface", "entity.name.type.interface, entity.name.type.trait, entity.name.interface"),
    ("type.parameter", "entity.name.type.parameter, variable.type.parameter"),
    ("enum", "entity.name.type.enum, entity.name.enum"),
    ("type.enum", "entity.name.type.enum, entity.name.enum"),
    ("variant", "variable.other.enummember, entity.name.constant.enum"),
    ("type.enum.member", "variable.other.enummember, entity.name.constant.enum"),
    ("property", "variable.other.property, variable.other.member, support.type.property-name, meta.object-literal.key, entity.name.tag.yaml"),
    ("variable.member", "variable.other.member"),
    ("variable.parameter", "variable.parameter"),
    ("variable.special", "variable.language"),
    ("namespace", "entity.name.namespace, entity.name.module, support.other.namespace"),
    ("lifetime", "storage.modifier.lifetime, entity.name.type.lifetime, punctuation.definition.lifetime"),
    ("label", "entity.name.label"),
    ("attribute", "entity.other.attribute-name, meta.attribute, meta.annotation"),
    ("tag", "entity.name.tag"),
    ("selector", "entity.name.tag.css, entity.other.attribute-name.class.css, entity.other.attribute-name.id.css"),
    ("selector.pseudo", "entity.other.attribute-name.pseudo-class, entity.other.attribute-name.pseudo-element"),
    ("preproc", "meta.preprocessor, keyword.control.directive"),
    ("title", "markup.heading, entity.name.section, punctuation.definition.heading"),
    ("emphasis", "markup.italic"),
    ("emphasis.strong", "markup.bold"),
    ("text.literal", "markup.raw, markup.inline.raw, markup.fenced_code"),
    ("link_text", "string.other.link, markup.link"),
    ("link_uri", "markup.underline.link"),
]


def load(path):
    text = re.sub(r"^\s*//.*$", "", path.read_text(), flags=re.M)
    return json.loads(text)


def parse(hexstr):
    h = hexstr.lstrip("#")
    if len(h) in (3, 4):  # CSS short form (#fff, #fff8)
        h = "".join(c * 2 for c in h)
    r, g, b = (int(h[i:i + 2], 16) for i in (0, 2, 4))
    a = int(h[6:8], 16) / 255 if len(h) == 8 else 1.0
    return r, g, b, a


def is_hex(v):
    """Some themes ship a key name or other junk where a colour belongs; those count as missing."""
    return isinstance(v, str) and re.fullmatch(r"#?([0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})", v) is not None


def visible(v):
    return is_hex(v) and parse(v)[3] > 0


def over(fg, bg):
    """Composite a possibly-translucent Zed color onto an opaque background."""
    r, g, b, a = parse(fg)
    br, bgg, bb = bg
    return tuple(round(c * a + d * (1 - a)) for c, d in zip((r, g, b), (br, bgg, bb)))


def mix(fg, bg, t):
    return tuple(round(c * t + d * (1 - t)) for c, d in zip(fg, bg))


def shift(c, delta):
    """Same step as shift_luminance in theme/pi/color.rs."""
    return tuple(max(0, min(255, v + delta)) for v in c)


def dist(a, b):
    return sum((x - y) ** 2 for x, y in zip(a, b)) ** 0.5


def contrast(a, b):
    """WCAG ratio, as in theme/tokyonight.rs."""
    def lum(c):
        r, g, b = (v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4 for v in (x / 255 for x in c))
        return 0.2126 * r + 0.7152 * g + 0.0722 * b
    hi, lo = sorted((lum(a), lum(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


def lift(c, floor, bg, toward):
    """Step `c` toward a stronger colour until it reaches `floor`:1 on `bg`."""
    for i in range(21):
        out = mix(toward, c, i / 20)
        if contrast(out, bg) >= floor:
            return out
    return toward


UI_FALLBACKS = {
    "text.muted": ("text.placeholder", "editor.line_number", "text"),
    "text.placeholder": ("text.muted", "editor.line_number", "text"),
    "text.accent": ("border.focused", "terminal.ansi.blue", "text"),
    "info": ("text.accent", "terminal.ansi.blue", "border.focused"),
    "error": ("terminal.ansi.red", "deleted"),
    "success": ("terminal.ansi.green", "created"),
    "terminal.ansi.cyan": ("terminal.ansi.bright_cyan", "syntax:tag"),
    "terminal.ansi.magenta": ("terminal.ansi.bright_magenta", "syntax:variable.special"),
    "warning": ("terminal.ansi.yellow",),
    "created": ("terminal.ansi.green", "success"),
    "deleted": ("terminal.ansi.red", "error"),
    "modified": ("terminal.ansi.yellow", "warning"),
    "border": ("border.variant", "text.placeholder"),
    "border.variant": ("border", "text.placeholder"),
    "border.focused": ("border", "text.accent"),
    "border.selected": ("border.focused", "border"),
    "editor.line_number": ("text.muted", "text.placeholder"),
    "editor.foreground": ("text",),
    "text": ("editor.foreground",),
    "scrollbar.track.background": ("editor.background",),
    "scrollbar.thumb.background": ("border", "text.placeholder"),
}

SYNTAX_FALLBACKS = {
    "title": ("keyword", "function"),
    "text.literal": ("string",),
    "link_text": ("link_uri", "string"),
    "link_uri": ("link_text", "string"),
    "type": ("constructor", "keyword"),
    "boolean": ("constant", "number"),
    "constant": ("boolean", "number"),
    "function": ("title", "tag"),
}


class Port:
    def __init__(self, style):
        self.s = style
        self.syn = style.get("syntax", {})
        # A blurred theme clears the editor background and tints the window instead. Take whichever is painted and drop
        # its alpha: the base stays opaque here, and see-through belongs to `[ui] glass`.
        painted = style["editor.background"] if visible(style["editor.background"]) else style["background"]
        self.base = parse(painted)[:3]

    def ui(self, *keys):
        """First key with a visible (alpha > 0) value, composited over the editor bg."""
        # Sparse themes omit keys the richer ones define; UI_FALLBACKS supplies near-equivalents last
        for k in keys + tuple(a for k in keys for a in UI_FALLBACKS.get(k, ())):
            v = (self.syn.get(k[7:]) or {}).get("color") if k.startswith("syntax:") else self.s.get(k)
            if visible(v):
                return over(v, self.base)
        raise KeyError(keys)

    def player(self, key, *fallback):
        """`players[0]` colour; themes without one use the first visible UI key given."""
        v = (self.s.get("players") or [{}])[0].get(key)
        return over(v, self.base) if visible(v) else self.ui(*fallback)

    def syntax(self, *keys):
        for k in keys + tuple(a for k in keys for a in SYNTAX_FALLBACKS.get(k, ())):
            v = (self.syn.get(k) or {}).get("color")
            if visible(v):
                return over(v, self.base)
        raise KeyError(keys)

    def first_distinct(self, *keys):
        for k in keys:
            v = self.s.get(k)
            if visible(v) and over(v, self.base) != self.base:
                return over(v, self.base)
        return self.base  # nothing painted: enrich derives one

    def colors(self):
        p, s = self, self.ui
        selection = self.player("selection", "element.selected", "text.accent")
        deleted, created = s("deleted"), s("created")
        def band(key):
            return self.first_distinct(key)
        del_bg, ins_bg = band("deleted.background"), band("created.background")
        if del_bg == ins_bg or self.base in (del_bg, ins_bg):
            # Zed themes that share one band colour (or lack it) get 22% tints of each fg instead.
            del_bg = mix(deleted, self.base, 0.22)
            ins_bg = mix(created, self.base, 0.22)
        code_bg = p.first_distinct("elevated_surface.background", "surface.background",
                                   "panel.background", "editor.active_line.background", "element.hover")
        return {
            "bg_base": self.base,
            "bg_light": p.first_distinct("editor.active_line.background", "element.hover"),
            "bg_dark": code_bg,
            "bg_highlight": s("element.selected", "ghost_element.selected"),
            "bg_hover": s("element.hover", "ghost_element.hover"),
            "bg_terminal": p.first_distinct("terminal.background"),
            "accent_user": s("editor.foreground", "text"),
            "accent_assistant": p.syntax("keyword"),
            "accent_thinking": p.syntax("keyword"),
            "accent_tool": s("text.muted"),
            "accent_system": s("info"),
            "accent_error": s("error"),
            "accent_success": s("success"),
            "accent_running": p.syntax("keyword"),
            "accent_skill": s("info"),
            "text_primary": s("text"),
            "text_secondary": s("editor.foreground", "text"),
            "gray_dim": s("text.placeholder", "editor.line_number"),
            "gray": p.syntax("comment"),
            "gray_bright": s("text.muted"),
            "command": s("terminal.ansi.yellow"),
            "path": p.syntax("boolean", "constant"),
            "running": s("terminal.ansi.cyan"),
            "warning": s("warning"),
            "fuzzy_accent": s("text.accent"),
            "accent_plan": s("modified", "terminal.ansi.yellow"),
            "accent_verify": s("terminal.ansi.magenta"),
            "accent_remember": s("created", "success"),
            # Borderless variants paint borders at alpha 0; fall back to the selected-element fill.
            "selection_border": s("border.selected", "element.selected"),
            "hover_border": s("border.variant", "element.hover"),
            "prompt_border": s("border", "element.hover"),
            "prompt_border_active": s("border.focused", "element.selected"),
            "accent_model": p.syntax("type"),
            "scrollbar_bg": p.first_distinct("scrollbar.track.background"),
            "scrollbar_fg": s("scrollbar.thumb.background"),
            "diff_delete_bg": del_bg,
            "diff_delete_fg": deleted,
            "diff_insert_bg": ins_bg,
            "diff_insert_fg": created,
            "diff_equal_fg": p.syntax("comment"),
            "diff_gutter_fg": s("editor.line_number"),
            "bg_visual": selection,
            "paste_bg": code_bg,
            "paste_fg": s("text.muted"),
            "paste_dim": s("text.placeholder"),
            "md_heading_h1": p.syntax("title"),
            "md_heading_h2": p.syntax("title"),
            "md_heading_h3": p.syntax("title"),
            "md_heading_h4": p.syntax("title"),
            "md_heading_h5": s("text.muted"),
            "md_heading_h6": p.syntax("comment"),
            "md_code": p.syntax("text.literal", "string"),
            "md_task_checked": s("created", "success"),
            "md_task_unchecked": s("text.muted"),
            "md_muted": p.syntax("comment"),
            "md_code_bg": code_bg,
            "md_text": s("editor.foreground", "text"),
            "link_fg": p.syntax("link_text", "link_uri"),
        }

    def heading_mods(self):
        # Grok strips the `#` markers Zed keeps visible, so h1-h4 stay bold even when `title` is regular weight.
        italic = (self.syn.get("title") or {}).get("font_style") == "italic"
        top = "Modifier::BOLD.union(Modifier::ITALIC)" if italic else "Modifier::BOLD"
        return {f"md_heading_h{i}_mod": top if i <= 5 else "Modifier::empty()" for i in range(1, 7)}


FIELD_ORDER = [
    "bg_base", "bg_light", "bg_dark", "bg_highlight", "bg_hover", "bg_terminal",
    "accent_user", "accent_assistant", "accent_thinking", "accent_tool", "accent_system",
    "accent_error", "accent_success", "accent_running", "accent_skill",
    "text_primary", "text_secondary", "gray_dim", "gray", "gray_bright",
    "command", "path", "running", "warning", "fuzzy_accent", "accent_plan", "accent_verify",
    "accent_remember", "selection_border", "hover_border", "prompt_border", "prompt_border_active",
    "accent_model", "scrollbar_bg", "scrollbar_fg",
    "diff_delete_bg", "diff_delete_fg", "diff_insert_bg", "diff_insert_fg", "diff_equal_fg", "diff_gutter_fg",
    "bg_visual", "paste_bg", "paste_fg", "paste_dim",
    "md_heading_h1", "md_heading_h1_mod", "md_heading_h2", "md_heading_h2_mod",
    "md_heading_h3", "md_heading_h3_mod", "md_heading_h4", "md_heading_h4_mod",
    "md_heading_h5", "md_heading_h5_mod", "md_heading_h6", "md_heading_h6_mod",
    "md_code", "md_task_checked", "md_task_unchecked", "md_muted", "md_quote", "md_code_bg", "md_text", "link_fg",
]


# Hand-picked blockquote colours (md_quote): distinct from body, code, link and muted text.
# A theme without a row gets one picked from its own accents by the same rule.
MD_QUOTE = {
    "kanso_mist": (220, 165, 97), "kanagawa_wave": (210, 126, 153), "kanagawa": (220, 165, 97),
    "jetbrains_islands_dark": (207, 142, 109), "night_owl": (199, 146, 234), "one_dark_pro": (198, 120, 221),
    "nstlgy_dark": (203, 166, 247), "severance_dark": (255, 204, 128), "quasi_monochrome_dark": (255, 215, 0),
    "jetbrains_islands_light": (168, 92, 0), "monosami_light": (130, 70, 30), "monosami_ink_light": (30, 100, 105),
    # Batch 2: picked from each theme's own syntax/UI tokens (contrast >= 4.5 and >= 60 from body, code, link, muted);
    # the light ones are darkened versions of their accent because Zed's own light accents fail 4.5:1.
    "dracula": (139, 233, 253), "ayu_darker": (90, 193, 254), "fleet_dark": (235, 200, 141),
    "carbonfox": (61, 219, 217), "kanagawa_dragon": (255, 158, 59), "kanso_ink": (220, 165, 97),
    "fleet_light": (163, 29, 141), "dayfox": (172, 84, 2), "kanagawa_lotus": (143, 76, 0),
    "kanso_pearl": (194, 64, 68),
}

# Hand-tuned selection fills that shipped before the port was generated. Zed's own value fails
# visibility_tests (selection must stand >= 1.25:1 off bg_light and bg_base); edit here, not in zed_ports.rs.
BG_VISUAL_OVERRIDE = {"kanso_mist": (24, 25, 30), "one_dark_pro": (60, 67, 80), "dracula": (95, 84, 120),
    # Zed's fill is 1.6:1 low on text contrast; no warm fill clears 4.5:1 text and 1.25:1 bands, so this is the closest that does.
    "kanagawa_lotus": (192, 208, 156)}


# Thin keyboard-focus outlines need more contrast than selection fills.
FOCUS_BORDERS = {"kanagawa_lotus": (67, 42, 98), "monosami_ink_light": (54, 50, 41)}

# Contrast floors (WCAG ratio on bg_base).
FLOOR_BODY = 4.5  # body text, and body text on every surface it is drawn over
FLOOR_ACCENT = 3.0  # accents, headings, code, links, secondary text
FLOOR_DIM = 2.0  # the dimmest grey, line numbers, the focused prompt outline
SELECTION_STEP = 1.25  # bg_visual against bg_base and bg_light
QUOTE_GAP = 60.0  # md_quote against body, code, link and muted text (RGB distance)

SAME = 4.0  # RGB distance at or below which two colours count as one

# Jobs that must not share a colour. Order is priority: the first job keeps the source colour, later repeats get a new one.
SURFACES = ["bg_light", "bg_highlight", "bg_hover", "bg_dark", "md_code_bg", "paste_bg", "bg_terminal", "scrollbar_bg"]
GREYS = ["text_primary", "text_secondary", "gray_bright", "gray", "gray_dim"]
ACCENTS = ["accent_assistant", "accent_error", "accent_success", "warning", "accent_model", "accent_system", "running",
           "accent_verify", "path", "fuzzy_accent", "command", "accent_plan", "accent_remember", "accent_running",
           "accent_skill", "accent_user", "accent_thinking", "accent_tool"]
HEADINGS = [f"md_heading_h{i}" for i in range(1, 7)]
MARKDOWN = ["md_code", "link_fg", "md_muted", "md_task_checked", "md_task_unchecked"]
BORDERS = ["prompt_border_active", "selection_border", "prompt_border", "hover_border"]
DISTINCT = [["bg_base", "bg_visual"] + SURFACES, GREYS, ACCENTS, HEADINGS, ["md_text", "md_quote"] + MARKDOWN,
            BORDERS, ["diff_equal_fg", "diff_gutter_fg"], ["bg_base", "diff_delete_bg", "diff_insert_bg"],
            ["paste_fg", "paste_dim"], ["scrollbar_bg", "scrollbar_fg"]]

# Where a repeated accent or heading looks first: other source tokens of the theme that suit the job.
ALTERNATES = {
    "accent_model": ["constructor", "property"],
    "accent_system": ["terminal.ansi.blue", "function"],
    "running": ["terminal.ansi.bright_cyan", "operator"],
    "accent_verify": ["terminal.ansi.bright_magenta", "number"],
    "path": ["number", "attribute"],
    "fuzzy_accent": ["text.accent", "function", "link_uri"],
    "command": ["terminal.ansi.bright_yellow", "function"],
    "accent_plan": ["terminal.ansi.yellow", "terminal.ansi.bright_yellow"],
    "accent_remember": ["terminal.ansi.green", "terminal.ansi.bright_green", "string"],
    "accent_running": ["operator", "terminal.ansi.bright_blue"],
    "accent_skill": ["attribute", "string.special", "string.escape"],
    "accent_user": ["function", "text.accent", "tag"],
    "md_heading_h2": ["function", "keyword"],
    "md_heading_h3": ["type", "number", "constant"],
    "md_heading_h4": ["string", "property", "tag"],
    "md_code": ["string", "string.special", "constant"],
    "link_fg": ["link_uri", "function", "tag"],
}

# (partner job, share of the partner) blends tried before the general search; the first four are map.rs's own.
BLENDS = {
    "accent_remember": [("accent_assistant", 0.4)],
    "md_heading_h2": [("accent_assistant", 0.35), ("accent_system", 0.35)],
    "md_heading_h3": [("warning", 0.4)],
    "gray_bright": [("text_primary", 0.45)],
    "accent_thinking": [("gray", 0.5), ("gray", 0.35)],
    "accent_running": [("running", 0.4), ("accent_system", 0.4)],
    "accent_plan": [("path", 0.4), ("accent_error", 0.25)],
    "accent_tool": [("accent_system", 0.3)],
    "accent_user": [("fuzzy_accent", 0.5)],
}


def far(c, taken, gap):
    return all(dist(c, t) >= gap for t in taken)


def repeats(c, fields, taken=()):
    """Fields whose colour an earlier field, or `taken`, already has."""
    seen, out = list(taken), []
    for f in fields:
        if far(c[f], seen, SAME + 0.01):
            seen.append(c[f])
        else:
            out.append(f)
    return out, seen


def pick(options, taken, gaps, ok, what):
    """First option far enough from `taken` that passes `ok`; the gap relaxes only when nothing fits."""
    options = list(options)
    for gap in gaps:
        for o in options:
            if ok(o) and far(o, taken, gap):
                return o
    raise SystemExit(f"zed_port: no distinct readable colour left for {what}")


def token(port, key):
    """A colour the theme itself defines, or None; no fallback chains."""
    v = (port.syn.get(key) or {}).get("color") if key in port.syn else port.s.get(key)
    return over(v, port.base) if visible(v) else None


def enrich(fn, port):
    c = port.colors()
    base = c["bg_base"]
    dark = contrast(base, (255, 255, 255)) > contrast(base, (0, 0, 0))
    ink = (255, 255, 255) if dark else (0, 0, 0)
    up = 1 if dark else -1
    if fn in FOCUS_BORDERS:
        c["selection_border"] = FOCUS_BORDERS[fn]

    # Text first: everything else is judged against it.
    for f in ("text_primary", "text_secondary", "md_text"):
        c[f] = lift(c[f], FLOOR_BODY, base, ink)
    text = c["text_primary"]

    def readable(floor):
        return lambda o: contrast(o, base) >= floor

    def holds_text(o):
        return min(contrast(text, o), contrast(c["md_text"], o)) >= FLOOR_BODY

    # Surfaces. A fill too strong for body text steps back toward the page.
    for f in SURFACES[:-1] + ["diff_delete_bg", "diff_insert_bg"]:
        c[f] = next(o for o in (mix(c[f], base, 1 - i / 20) for i in range(21)) if holds_text(o))
    todo, taken = repeats(c, SURFACES, [base])
    if fn in BG_VISUAL_OVERRIDE:
        c["bg_visual"] = BG_VISUAL_OVERRIDE[fn]
    else:
        # Selection must stand off the page and the message band, and carry body text.
        # Try the source fill, then stronger and weaker tints of it, the accent and the ink.
        # A message band that leaves no room for all three steps back toward the page.
        sel = (port.s.get("players") or [{}])[0].get("selection")
        hues = ([parse(sel)[:3]] if visible(sel) else []) + [c["fuzzy_accent"], c["accent_assistant"], ink]
        fills = [c["bg_visual"]] + [mix(hue, base, t / 100) for hue in hues for t in range(16, 80, 3)]
        band = c["bg_light"]
        for t in (1, 0.85, 0.7, 0.55, 0.4):
            c["bg_light"] = mix(band, base, t)
            fit = [o for o in fills if holds_text(o) and min(contrast(o, base), contrast(o, c["bg_light"])) >= SELECTION_STEP]
            if fit:
                break
        c["bg_visual"] = pick(fit, taken, (SAME + 0.01,), holds_text, f"{fn}.bg_visual")
        taken.append(c["bg_light"])
    taken.append(c["bg_visual"])
    for f in todo:
        src = c[f]
        steps = [tuple(max(0, min(255, round(b + (v - b) * t))) for v, b in zip(src, base)) for t in (0.5, 0.7, 0.35, 0.85, 1.2, 1.4)]
        # map.rs lifts surfaces off the canvas by 10 and 18; the rest fill the gaps between and beyond.
        steps += [shift(base, up * k) for k in (10, 18, 5, 14, 22, 26, 30, 34, 38, -5, -8, -12)]
        c[f] = pick(steps, taken, (7, 5), lambda o, f=f: holds_text(o) and (
            f != "bg_light" or contrast(o, c["bg_visual"]) >= SELECTION_STEP), f"{fn}.{f}")
        taken.append(c[f])

    # Greys: readable, one step each, strongest first.
    c["gray_bright"], c["gray"] = (lift(c[f], FLOOR_ACCENT, base, text) for f in ("gray_bright", "gray"))
    c["gray_dim"] = lift(c["gray_dim"], FLOOR_DIM, base, text)
    if contrast(c["gray_bright"], base) >= contrast(text, base):
        c["gray_bright"] = text  # stronger than body text is no grey: counts as a repeat
    todo, taken = repeats(c, GREYS)
    for f in todo:
        share, floor = {"text_secondary": (0.88, FLOOR_BODY), "gray_bright": (0.74, FLOOR_ACCENT),
                        "gray": (0.6, FLOOR_ACCENT), "gray_dim": (0.46, FLOOR_DIM)}[f]
        c[f] = pick([mix(text, base, share + d / 100) for d in (0, -4, 4, -8, 8, -12, 12, -16, -20, -24)],
                    taken, (14, 9, 6), readable(floor), f"{fn}.{f}")
        taken.append(c[f])
    c["gray_bright"], c["gray"], c["gray_dim"] = sorted(
        (c["gray_bright"], c["gray"], c["gray_dim"]), key=lambda o: contrast(o, base), reverse=True)

    def spread(fields, taken, gaps):
        """Lift each field to the accent floor, then give repeats another token of the theme or a blend."""
        for f in fields:
            c[f] = lift(c[f], FLOOR_ACCENT, base, text)
        todo, taken = repeats(c, fields, taken)
        for f in todo:
            options = [lift(o, FLOOR_ACCENT, base, text) for k in ALTERNATES.get(f, ()) if (o := token(port, k))]
            options += [mix(c[p], c[f], t) for p, t in BLENDS.get(f, ())]
            partners = [text, c["gray"], ink] + [c[p] for p in ACCENTS if p != f]
            options += [mix(p, c[f], t) for t in (0.3, 0.45, 0.6, 0.2, 0.75) for p in partners]
            c[f] = pick(options, taken, gaps, readable(FLOOR_ACCENT), f"{fn}.{f}")
            taken.append(c[f])

    quote = MD_QUOTE.get(fn)
    spread(ACCENTS, [c["text_primary"], c["text_secondary"], c["gray_bright"]], (24, 16, 10, 7))
    spread(HEADINGS, [], (24, 16, 10, 7))
    away = [quote] if quote else []

    # Markdown: a repeat keeps clear of the blockquote colour as well.
    for f in MARKDOWN:
        c[f] = lift(c[f], FLOOR_ACCENT, base, text)
    todo, taken = repeats(c, MARKDOWN, [c["md_text"]])
    clear = lambda o: contrast(o, base) >= FLOOR_ACCENT and far(o, away, QUOTE_GAP)
    for f in todo:
        options = [lift(o, FLOOR_ACCENT, base, text) for k in ALTERNATES.get(f, ()) if (o := token(port, k))]
        options += [mix(p, c[f], t) for t in (0.3, 0.45, 0.6, 0.2) for p in (c["accent_system"], text, c["gray"], c["accent_assistant"], ink)]
        c[f] = pick(options, taken, (24, 16, 10, 7), clear, f"{fn}.{f}")
        taken.append(c[f])
    if quote is None:
        # No hand-picked quote: the theme's own warm and accent colours first, darkened or lightened until they read.
        hues = [c[f] for f in ("path", "warning", "accent_plan", "accent_verify", "accent_error", "accent_model", "running", "accent_assistant")]
        clear_of = [c[f] for f in ("md_text", "md_code", "link_fg", "md_muted")]
        quote = pick([lift(mix(k, h, t), FLOOR_BODY, base, k) for t in (0, 0.15, 0.3) for k in (text, ink) for h in hues], clear_of, (QUOTE_GAP,),
                     lambda o: contrast(o, base) >= FLOOR_BODY and far(o, [c["md_task_checked"], c["md_task_unchecked"]], SAME + 0.01),
                     f"{fn}.md_quote")
    c["md_quote"] = quote

    # Diff text, paste text.
    c["diff_equal_fg"] = lift(c["diff_equal_fg"], FLOOR_ACCENT, base, text)
    c["diff_gutter_fg"] = lift(c["diff_gutter_fg"], FLOOR_DIM, base, text)
    if dist(c["diff_equal_fg"], c["diff_gutter_fg"]) <= SAME:
        c["diff_gutter_fg"] = pick([mix(c["diff_equal_fg"], base, t / 100) for t in (75, 85, 65, 90, 125)] + [mix(text, c["diff_equal_fg"], 0.2)],
                                   [c["diff_equal_fg"]], (12, 8), readable(FLOOR_DIM), f"{fn}.diff_gutter_fg")
    for f, bg in (("diff_delete_fg", "diff_delete_bg"), ("diff_insert_fg", "diff_insert_bg")):
        c[f] = lift(c[f], FLOOR_ACCENT, c[bg], ink)
    c["paste_fg"] = lift(c["gray_bright"], FLOOR_ACCENT, c["paste_bg"], ink)
    c["paste_dim"] = lift(c["gray_dim"], FLOOR_DIM, c["paste_bg"], ink)

    # Borders. Fainter than SAME against the page counts as missing.
    c["prompt_border_active"] = lift(c["prompt_border_active"], FLOOR_DIM, base, c["fuzzy_accent"])
    todo, taken = repeats(c, BORDERS, [base])
    for f in todo:
        floor = FLOOR_DIM if f == "prompt_border_active" else 1.15
        tints = {"prompt_border_active": (c["fuzzy_accent"], 70), "selection_border": (c["accent_assistant"], 55),
                 "prompt_border": (c["gray"], 45), "hover_border": (c["gray"], 28)}[f]
        c[f] = pick([mix(tints[0], base, (tints[1] + d) / 100) for d in (0, 8, -8, 16, -16, 24, 30)],
                    taken, (12, 8, 5), readable(floor), f"{fn}.{f}")
        taken.append(c[f])
    if contrast(c["scrollbar_fg"], c["scrollbar_bg"]) < 1.3:
        c["scrollbar_fg"] = lift(c["scrollbar_fg"], 1.3, c["scrollbar_bg"], c["gray"])
    return c


def check(fn, c):
    """Every rule a port must keep. Returns the broken ones."""
    base, bad = c["bg_base"], []

    def at_least(a, b, floor):
        r = contrast(c[a], c[b])
        if r < floor:
            bad.append(f"{fn}: {a} on {b} is {r:.2f}:1, needs {floor}:1")

    for f in ("text_primary", "text_secondary", "md_text", "md_quote"):
        at_least(f, "bg_base", FLOOR_BODY)
    for bg in SURFACES[:-1] + ["bg_visual", "diff_delete_bg", "diff_insert_bg"]:
        at_least("text_primary", bg, FLOOR_BODY)
    for f in ["gray_bright", "gray", "diff_equal_fg"] + ACCENTS + HEADINGS + MARKDOWN:
        at_least(f, "bg_base", FLOOR_ACCENT)
    for f in ("gray_dim", "diff_gutter_fg", "prompt_border_active"):
        at_least(f, "bg_base", FLOOR_DIM)
    for f in ("bg_base", "bg_light"):
        at_least("bg_visual", f, SELECTION_STEP)
    at_least("diff_delete_fg", "diff_delete_bg", FLOOR_ACCENT)
    at_least("diff_insert_fg", "diff_insert_bg", FLOOR_ACCENT)
    at_least("paste_fg", "paste_bg", FLOOR_ACCENT)
    at_least("paste_dim", "paste_bg", FLOOR_DIM)
    if fn in FOCUS_BORDERS:
        at_least("selection_border", "bg_base", FLOOR_ACCENT)
    for f in ("md_text", "md_code", "link_fg", "md_muted"):
        if dist(c["md_quote"], c[f]) < QUOTE_GAP:
            bad.append(f"{fn}: md_quote is {dist(c['md_quote'], c[f]):.0f} from {f}, needs {QUOTE_GAP:.0f}")
    for group in DISTINCT:
        for i, a in enumerate(group):
            for b in group[i + 1:]:
                if dist(c[a], c[b]) <= SAME:
                    bad.append(f"{fn}: {a} and {b} are the same colour")
    return bad


def rust_fn(fn, name, port, colors):
    mods = port.heading_mods()
    lines = [f"    /// {name} (Zed), ported by scripts/themes/zed_port.py.",
             f"    pub const fn {fn}() -> Self {{", "        Self {"]
    for f in FIELD_ORDER:
        if f in mods:
            lines.append(f"            {f}: {mods[f]},")
        else:
            r, g, b = colors[f]
            lines.append(f"            {f}: rgb({r}, {g}, {b}), // #{r:02x}{g:02x}{b:02x}")
    lines += ["        }", "    }"]
    return "\n".join(lines)


def hexc(c):
    return "#%02x%02x%02x" % c


def tmtheme(name, port, colors):
    out = ['<?xml version="1.0" encoding="UTF-8"?>',
           '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">',
           '<plist version="1.0">', "<dict>",
           "\t<key>name</key>", f"\t<string>{name}</string>",
           "\t<key>settings</key>", "\t<array>"]

    def entry(label, scope, settings):
        out.append("\t\t<dict>")
        if label:
            out.extend(["\t\t\t<key>name</key>", f"\t\t\t<string>{label}</string>",
                        "\t\t\t<key>scope</key>", f"\t\t\t<string>{scope}</string>"])
        out.extend(["\t\t\t<key>settings</key>", "\t\t\t<dict>"])
        for k, v in settings.items():
            out.extend([f"\t\t\t\t<key>{k}</key>", f"\t\t\t\t<string>{v}</string>"])
        out.extend(["\t\t\t</dict>", "\t\t</dict>"])

    entry(None, None, {
        "background": hexc(port.base),
        "caret": hexc(port.player("cursor", "editor.foreground")),
        "foreground": hexc(port.ui("editor.foreground", "text")),
        "lineHighlight": hexc(colors["bg_light"]),
        "selection": hexc(colors["bg_visual"]),
    })
    for key, scope in SYNTAX_SCOPES:
        tok = port.syn.get(key) or {}
        if not visible(tok.get("color")):
            continue
        settings = {"foreground": hexc(lift(over(tok["color"], port.base), FLOOR_ACCENT, port.base, colors["text_primary"]))}
        style = []
        if (tok.get("font_weight") or 400) >= 700:
            style.append("bold")
        if tok.get("font_style") == "italic":
            style.append("italic")
        settings["fontStyle"] = " ".join(style)
        entry(key, scope, settings)
    for label, scope, key in [("inserted", "markup.inserted", "created"),
                              ("deleted", "markup.deleted", "deleted"),
                              ("changed", "markup.changed", "modified"),
                              ("invalid", "invalid, invalid.illegal", "error")]:
        entry(label, scope, {"foreground": hexc(lift(port.ui(key), FLOOR_ACCENT, port.base, colors["text_primary"]))})
    out += ["\t</array>", "</dict>", "</plist>", ""]
    return "\n".join(out)


def main():
    src, root = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    render = root / "crates/codegen/xai-grok-pager-render"
    fns, syntax, broken = [], {}, []
    for slug, fn, file, name in PORTS:
        themes = load(src / file)["themes"]
        theme = next(t for t in themes if t["name"] == name)
        port = Port(theme["style"])
        colors = enrich(fn, port)
        broken += check(fn, colors)
        fns.append(rust_fn(fn, name, port, colors))
        syntax[slug] = tmtheme(name, port, colors)
    if broken:
        raise SystemExit("zed_port: nothing written, rules broken:\n  " + "\n  ".join(broken))
    for slug, text in syntax.items():
        (render / "assets" / f"{slug}.tmTheme").write_text(text)
    body = "\n\n".join(fns)
    rs_text = (
        "//! Faithful ports of Zed themes. Generated by `scripts/themes/zed_port.py`; edit the script, not this file.\n"
        "//! Token mapping: docs/custom/THEMES.md.\n\n"
        "use ratatui::style::{Color, Modifier};\n\n"
        "use super::tokyonight::Theme;\n\n"
        "const fn rgb(r: u8, g: u8, b: u8) -> Color {\n    Color::Rgb(r, g, b)\n}\n\n"
        f"impl Theme {{\n{body}\n}}\n")
    out = render / "src/theme/zed_ports.rs"
    out.write_text(rs_text)
    # Match the repo's rustfmt output so regeneration leaves no diff; skip if rustfmt is absent.
    cmd = ["rustfmt", "--edition", "2024", str(out)]
    if (root / "rustfmt.toml").exists():
        cmd[1:1] = ["--config-path", str(root / "rustfmt.toml")]
    try:
        subprocess.run(cmd, check=True)
    except FileNotFoundError:
        pass


if __name__ == "__main__":
    main()
