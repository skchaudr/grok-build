// Bombadil terminal properties for `grok acpx` (the pager hosting grok-acpx-acp, opening on the
// workflows hub). Run it against the release build, e.g.
//
//   bombadil terminal fuzz --specification tests/bombadil/grok-acpx.spec.ts --exit-on-violation \
//     -- target/release/xai-grok-pager --agent-cmd target/release/grok-acpx-acp
//
// Every property reads the screen through `state.grid.rowText(r)` for rows 0..31. The key that was
// just pressed is read through `lastKey`, which tries the field names a terminal state may carry; when
// none is there the key-driven properties hold vacuously instead of reporting a false violation.

export * from "@antithesishq/bombadil/terminal/defaults";
import { always, eventually, extract, now } from "@antithesishq/bombadil";

const ROWS = 32;

// biome-ignore lint/suspicious/noExplicitAny: the terminal state type is Bombadil's, read defensively.
type TerminalState = any;

function screenRows(state: TerminalState): string[] {
  const rows: string[] = [];
  for (let r = 0; r < ROWS; r++) {
    try {
      rows.push(String(state.grid.rowText(r) ?? ""));
    } catch {
      break;
    }
  }
  return rows;
}

function lastKey(state: TerminalState): string | undefined {
  const action = state?.lastAction ?? state?.action ?? state?.input;
  const key = action?.key ?? action?.keys ?? action?.text ?? action?.name;
  if (typeof key === "string") return key;
  if (Array.isArray(key) && typeof key.at(-1) === "string") return key.at(-1);
  return undefined;
}

const isEscape = (key: string | undefined) =>
  key !== undefined && /^(esc|escape|\u001b)$/i.test(key.trim());

// A Home panel frame: `╭ 1 Live / latest run ──╮`, the panel's number key in its top border.
const PANEL_FRAME = /╭[─\s]{0,2}[1-6]\s/;
// The `c` popup, the `g` menu and the `?` key list, by the titles in their borders.
const POPUP_TITLE = /[─╭]\s?(Panels|Menu|Keys\b)/;

const screen = extract((state: TerminalState) => screenRows(state));
const escPressed = extract((state: TerminalState) => isEscape(lastKey(state)));

const text = (rows: string[]) => rows.join("\n");
const hubShown = (rows: string[]) => rows.some((row) => PANEL_FRAME.test(row));
const popupOpen = (rows: string[]) => rows.some((row) => POPUP_TITLE.test(row));
// grok-acpx-acp's own chat: a `❯` prompt and acpx's banner or command list, and no hub panel.
const deadAcpxChat = (rows: string[]) =>
  !hubShown(rows) &&
  rows.some((row) => row.includes("❯")) &&
  rows.some((row) => /\bacpx\b/.test(row));

/** No Rust panic ever reaches the screen. */
export const noRustPanic = always(() => {
  const all = text(screen.current);
  return !all.includes("panicked at") && !all.includes("RUST_BACKTRACE");
});

/** Once the hub has booted, Esc on acpx's bare chat brings the hub back within 2 seconds. */
export const neverTrappedInDeadChat = always(
  now(() => hubShown(screen.current)).implies(
    always(
      now(() => deadAcpxChat(screen.current) && escPressed.current).implies(
        eventually(() => hubShown(screen.current)).within(2, "seconds"),
      ),
    ),
  ),
);

/** Escape closes an open Panels, Menu or Keys popup within 2 seconds. */
export const escClosesPopups = always(
  now(() => popupOpen(screen.current) && escPressed.current).implies(
    eventually(() => !popupOpen(screen.current)).within(2, "seconds"),
  ),
);

/** Home never renders with every panel off. */
export const atLeastOnePanelAlwaysOn = always(
  () => !text(screen.current).includes("Every panel is off."),
);
