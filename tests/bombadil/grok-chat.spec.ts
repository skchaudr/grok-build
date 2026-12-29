// Bombadil terminal properties for a chat and the session list beside it. grok-chat.sh saves the chats, starts Grok on
// them without a model or a network, and runs this against the release build:
//
//   zsh tests/bombadil/grok-chat.sh target/release /tmp/grok-chat-home
//
// Every line of a saved chat carries its name and a number (`ALPHA-012`), so the rows of the screen tell which chat is
// shown and where in it the view is. Bombadil chooses the order of the keys; each property says what a key must do.

export { noReplacementChars } from "@antithesishq/bombadil/terminal/defaults";
import { always, eventually, next, now } from "@antithesishq/bombadil";
import { actions, extract, weighted } from "@antithesishq/bombadil/terminal";

// biome-ignore lint/suspicious/noExplicitAny: the terminal state type is Bombadil's, read defensively.
type TerminalState = any;

const ROWS = 40;
/** The list is 32 columns wide, and the last one is its border. */
const LIST_EDGE = 31;
const BAR = "\u258f";

const KEY = {
  tab: "\t",
  enter: "\r",
  esc: "\x1b",
  up: "\x1b[A",
  down: "\x1b[B",
  f6: "\x1b[17~",
  // Ctrl+[ as a terminal with the Kitty keyboard protocol sends it; without that protocol it is Esc.
  previous: "\x1b[91;5u",
  next: "\x1b[93;5u",
  pageUp: "\x1b[5;5~",
  pageDown: "\x1b[6;5~",
  /** The report that the terminal has the focus. It changes nothing: a look at the screen without a key. */
  look: "\x1b[I",
};

interface Screen {
  text: string;
  key: string | undefined;
  /** The names of the session list from top to bottom, or null while it is closed. */
  list: string[] | null;
  /** The rows of the list with a bar at the left: the open chat, and the highlight while the list has the keyboard. */
  marked: string[];
  /** What has the keyboard, by the hints of the last row that has any. */
  focus: "list" | "copy" | "chat" | "prompt" | "other";
  /** The chat on screen, by the names in its lines. */
  chat: string | null;
  /** The numbers of its lines on screen. */
  lines: number[];
  quotes: number;
}

function read(state: TerminalState): Screen {
  const rows: string[] = [];
  for (let r = 0; r < ROWS; r++) {
    try {
      rows.push(String(state.grid.rowText(r) ?? ""));
    } catch {
      break;
    }
  }
  const cells = rows.map((row) => Array.from(row));
  const open = cells.filter((row) => row[LIST_EDGE] === "│").length > rows.length / 2 && rows.some((row) => row.includes("New Agent"));
  const list: string[] = [];
  const marked: string[] = [];
  const names = /\b(Alpha|Bravo|Charlie|Delta) chat/;
  if (open) {
    for (const row of cells) {
      const name = names.exec(row.slice(0, LIST_EDGE).join(""))?.[1]?.toUpperCase();
      if (name === undefined) continue;
      list.push(name);
      if (row[0] === BAR) marked.push(name);
    }
  }
  const body = cells.map((row) => (open ? row.slice(LIST_EDGE + 1) : row).join(""));
  const footer = body.slice(-3).join("\n");
  const focus = /close list/.test(footer)
    ? "list"
    : /:reply to line|:other end|:clear/.test(footer)
      ? "copy"
      : /:reply/.test(footer)
        ? "chat"
        : body.some((row) => row.includes("❯"))
          ? "prompt"
          : "other";
  // The prompt can hold quotes of the chat, so a quoted line does not count as a line of it.
  const found = body.flatMap((row) => {
    if (/>\s.*(ALPHA|BRAVO|CHARLIE|DELTA)-\d{3}/.test(row)) return [];
    const hit = /\b(ALPHA|BRAVO|CHARLIE|DELTA)-(\d{3})\b/.exec(row);
    return hit ? [{ chat: hit[1] ?? "", line: Number(hit[2]) }] : [];
  });
  const typed = state?.lastAction?.TypeText;
  return {
    text: rows.join("\n"),
    key: typeof typed === "string" ? typed : undefined,
    list: open ? list : null,
    marked,
    focus,
    chat: found.at(-1)?.chat ?? null,
    lines: found.map((hit) => hit.line),
    quotes: body.filter((row) => />\s.*(ALPHA|BRAVO|CHARLIE|DELTA)-\d{3}/.test(row)).length,
  };
}

const screen = extract((state: TerminalState) => read(state));

/** The highlighted chat: the marked row that is not the open one, else the open one. */
const highlighted = (s: Screen) => s.marked.find((name) => name !== s.chat) ?? s.marked[0];
const inChat = (s: Screen) => s.focus === "chat" || s.focus === "copy";

/** After `key` was pressed in a state for which `when` holds, `then` must hold within two seconds. */
const afterKey = (
  keys: string[],
  when: (before: Screen) => boolean,
  then: (after: Screen, before: Screen) => boolean,
) =>
  always(() => {
    const before = screen.current;
    const applies = when(before);
    return next(
      now(() => applies && keys.includes(screen.current.key ?? "")).implies(
        eventually(() => then(screen.current, before)).within(2, "seconds"),
      ),
    );
  });

/** No Rust panic ever reaches the screen. */
export const noRustPanic = always(
  () => !screen.current.text.includes("panicked at") && !screen.current.text.includes("RUST_BACKTRACE"),
);

/** The saved chats are read: the list groups them and the resumed one is on screen. */
export const chatsAreListed = eventually(() => {
  const { list, chat } = screen.current;
  return chat !== null && ["ALPHA", "BRAVO", "CHARLIE"].every((name) => list?.includes(name));
}).within(15, "seconds");

/** `Tab` goes from the prompt into the chat, and from the chat to the prompt. */
export const tabEntersTheChat = afterKey([KEY.tab], (s) => s.focus === "prompt" && s.chat !== null, inChat);
export const tabReturnsToThePrompt = afterKey([KEY.tab], inChat, (s) => s.focus === "prompt");

/** `Enter` in the chat quotes what the cursor is on, or the selection, into the prompt, and moves there. */
export const enterReplies = afterKey(
  [KEY.enter],
  (s) => inChat(s) && s.lines.length > 0,
  (s) => s.focus === "prompt" && s.quotes > 0,
);

/** `Tab` after a reply shows the place it was given at. The prompt may have grown over a part of it. */
let repliedAt: Screen | null = null;
export const tabComesBackToTheReply = always(() => {
  const before = screen.current;
  return next(() => {
    const after = screen.current;
    if (inChat(before) && after.key === KEY.enter) repliedAt = before;
    else if (after.key !== KEY.tab && after.key !== KEY.look) repliedAt = null;
    const place = repliedAt;
    if (place === null || after.key !== KEY.tab || before.focus !== "prompt") return true;
    repliedAt = null;
    return eventually(
      () =>
        inChat(screen.current) &&
        screen.current.chat === place.chat &&
        screen.current.lines.some((line) => place.lines.includes(line)),
    ).within(2, "seconds");
  });
});

/** `v` turns on copy mode; `Esc` leaves it once nothing is selected. */
export const vStartsCopyMode = afterKey(["v"], (s) => s.focus === "chat", (s) => s.focus === "copy");

/** `gg` shows the first line of the chat, `G` the last one. */
export const ggReachesTheTop = afterKey(["gg"], inChat, (s) => s.lines.includes(1));
export const gReachesTheBottom = afterKey(["G"], inChat, (s) => s.lines.includes(80));

/** Moving in the list leaves the chat beside it alone. */
export const movingOnlyHighlights = always(() => {
  const before = screen.current;
  return next(() => {
    const after = screen.current;
    const moved = before.focus === "list" && ["j", "k", KEY.up, KEY.down].includes(after.key ?? "");
    return !moved || after.focus !== "list" || after.chat === before.chat;
  });
});

/** `Enter` in the list opens the highlighted chat beside it, and the list stays. */
export const enterOpensTheHighlight = afterKey(
  [KEY.enter],
  (s) => s.focus === "list" && highlighted(s) !== undefined && highlighted(s) !== "DELTA",
  (s, before) => s.chat === highlighted(before) && s.list !== null,
);

/** The switch keys open the neighbour in the list's order, round its ends, and no row changes places. */
const neighbour = (keys: string[], step: number) =>
  afterKey(
    keys,
    // Another window's chat has other lines, and a list that is just changing has no fixed order.
    (s) => s.focus !== "list" && s.focus !== "other" && s.chat !== null && s.list !== null && s.list.length === 3 && s.marked[0] === s.chat,
    (s, before) => {
      const list = before.list ?? [];
      const wanted = list[(list.indexOf(before.chat ?? "") + step + list.length) % list.length];
      return s.chat === wanted && s.list !== null && list.every((name, i) => s.list?.filter((row) => list.includes(row))[i] === name);
    },
  );
export const nextKeyOpensTheNextChat = neighbour([KEY.next, KEY.pageDown], 1);
export const previousKeyOpensThePreviousChat = neighbour([KEY.pageUp], -1);

/** The marker is on the chat that is shown, however it was opened. */
export const theMarkerFollows = always(
  eventually(() => {
    const { list, chat, marked } = screen.current;
    return list === null || chat === null || marked.includes(chat);
  }).within(3, "seconds"),
);

/** F6 closes the list when it has the keyboard, and brings it back; closed, the footer names the key. */
export const f6ClosesTheList = afterKey([KEY.f6], (s) => s.focus === "list", (s) => s.list === null);
export const f6BringsTheListBack = afterKey(
  [KEY.f6],
  (s) => s.list === null && s.chat !== null,
  (s) => s.list !== null && s.focus === "list",
);
export const aClosedListNamesItsKey = always(
  eventually(() => screen.current.list !== null || screen.current.chat === null || /F6:sessions/i.test(screen.current.text)).within(
    2,
    "seconds",
  ),
);

/** The Grok that grok-chat.sh starts in another folder is listed while it runs, and goes when it quits. */
const secondIsListed = () => screen.current.list?.includes("DELTA") ?? false;
export const aSecondGrokIsListed = eventually(secondIsListed).within(35, "seconds");
export const aSecondGrokLeaves = always(
  now(secondIsListed).implies(
    eventually(() => screen.current.list !== null && !secondIsListed()).within(45, "seconds"),
  ),
);

// Keys are literals because each one is a command of the program. Only those that work in the current state are
// offered. `Enter` is left out in the prompt, where it would send a message, and there is no model to answer.
const press = (...keys: string[]) =>
  keys.map((key) => ({ TypeText: { Regexp: key.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&") } }));

const chatKeys = actions(() => {
  const s = screen.current;
  if (s.focus === "chat") return press("j", "k", "gg", "G", "v", KEY.up, KEY.down, KEY.tab, KEY.enter);
  if (s.focus === "copy") return press("j", "k", "w", "v", "V", "gg", "G", KEY.esc, KEY.tab, KEY.enter);
  return s.focus === "prompt" ? press(KEY.tab) : [];
});
const listKeys = actions(() => {
  const s = screen.current;
  if (s.focus !== "list") return [];
  return press("j", "k", KEY.up, KEY.down, KEY.f6, KEY.esc, ...(s.marked.length > 0 ? [KEY.enter] : []));
});
const switchKeys = actions(() => {
  const { focus } = screen.current;
  if (focus === "other") return [];
  // In copy mode Ctrl+[ is Esc.
  return press(KEY.next, KEY.pageDown, KEY.pageUp, ...(focus === "copy" ? [] : [KEY.previous]), KEY.f6);
});

// Always there: Bombadil stops when nothing can be pressed, as while Grok starts.
const look = actions(() => press(KEY.look));

export const keys = weighted([
  [6, chatKeys],
  [6, listKeys],
  [2, switchKeys],
  [1, look],
]);
