# gb-prime: Prime Agent on Grok Build’s TUI engine

`gb-prime` should feel like Prime Agent. Reuse Grok Build’s terminal rendering, conversation, composer, and session navigation. Use Prime’s statusline and compact agent/session list instead of copying Grok’s dashboard. This spec supersedes Handoff 004’s proposal to route `←` to Tasks.

## 1. Persistent statusline and activity summary

Keep the Prime statusline at the bottom of the conversation whether focus is in the composer, transcript, or inline Tasks. Show `← manage` when the composer can use it, with model, thinking level, and context usage on the same line when known. Below the separator, show the four live counts in native Prime order:

```text
← manage                                            gpt-6.2-sol:high · 81k (30%)
────────────────────────────────────────────────────────────────────────────────
 ◆ 0 subagents  ·  ◷ 0 heartbeats  ·  ▸ 1 shell  ·  ⚙ 0 factory
```

From the empty, focused composer, `↓` expands the statusline in place. It shows one compact row per category, not a second dashboard:

```text
 ◆ subagents   0 running · 1 idle · 11 inactive
 ◷ heartbeats  0 scheduled
 ▸ shells      1 running · 0 persistent  ·  python3 … · 735m 22s
 ⚙ factory     1 factory · 0 running
```

`Esc` dismisses the expanded summary and restores composer focus without changing the draft. Preserve keys already owned by completion, history, or other open controls. Use available terminal width for the detail; shorten command previews and optional metadata before hiding activity counts. Distinguish a confirmed zero from unavailable or stale data. Grok’s shortcut hints may remain in its shortcuts UI; they must not replace Prime’s statusline.

## 2. Agent and session management

`←` from a focused, empty composer opens management in one press. Keep Grok’s navigation into and out of a management view, but render a compact Prime-style list. Remove the Prime-specific `←` → Tasks route. Opening management must not depend on whether inline Tasks is visible or the Grok Dock is enabled.

```text
← back · Current session › subagents
> Search sessions

Session                         Model                  Cost     Age
Running (1)
• build                         deepseek-v4.1-flash        —     2m
Idle (1)
• prime-ui-glm                   glm-5.3:high           $4.97    11h
Inactive (1)
• prime-ui-build-check          gpt-6.2-sol:high        $0.55    11h
```

- Provide a top-level list of Prime sessions, including live and saved sessions, and a subagent list scoped to a selected parent. Show the scope in a breadcrumb. Group rows by Prime’s Running, Idle, and Inactive states. Don’t mix other harnesses’ sessions into the list.
- Use one row per session or child, with name first and model, cost, and age where available. Keep the name and selected row legible in a narrow pane. Omit empty groups and distinguish an empty list, a search with no matches, and an unavailable session list.
- Typing filters the current list. `↑`/`↓` and `Home`/`End` move selection; `Enter`/`→` opens the selected session or child. Provide access to a parent’s subagents from its row. `←`/`Esc` goes back one level; preserve selection and search on return. While editing a search, cursor movement takes priority.
- Open live sessions or children through their existing paths; load saved sessions by their Prime identity. Opening or browsing does not send a prompt. If an attach or load fails, show the actual error and keep the list usable.
- Keep `←` as cursor movement in a draft and preserve transcript folding and modal key ownership. In ordinary conversation navigation, `Tab`/`Shift+Tab` switch between editor and transcript without stopping in Tasks. Inline Tasks can still show current work inside the conversation; it is not the management screen.

## 3. Implementation boundary

Implement this in the Grok Build pager, scoped to Prime-backed sessions. Route management through `app/app_view.rs` and pane input through `app/agent_view/`; allocate the statusline in `app/agent_view/render.rs` and `views/agent.rs`. Reuse the existing session list and open/resume components where they fit the compact layout. Reuse `app/agent_view/prime_activity.rs` for activity and child data already exposed. Leave regular Grok and other ACP hosts unchanged.

Prime owns session identities, status, and activity. Confirm what the installed Prime build exposes for saved-session enumeration, membership/status, shell activity, and metadata before picking the data path. Reuse existing Prime interfaces and keep fetches off the render path. Do not use Grok’s session history as a fallback for Prime, or infer a session’s status from whether it appears in inline Tasks. If a required capability is missing, name the specific gap rather than shipping a fabricated zero or dropping saved sessions from the design.

## Acceptance

1. Launch `gb-prime` through the normal launcher. Switch between composer and transcript in both directions with Tasks empty and populated. The statusline stays put and no extra focus stop appears.
2. Press `↓` from the empty composer. All four summary rows appear; `Esc` restores composer focus. Check zero, live, and unavailable activity data and a short terminal.
3. Press `←` from the empty composer with Dock on and off. The same management list opens and remains focused after rendering. Check a nonempty draft, transcript focus, and a modal to ensure their keys are not stolen.
4. Search for a saved Prime session, open it without sending a prompt, and return to the same list position. Open an active parent’s subagent list and a child transcript, then navigate back. Exercise a failed attach without losing the list.
5. Compare one rebuilt `gb-prime` pane side by side with native Prime. Check that regular Grok still reaches its own dashboard and retains its normal footer and keyboard behavior.
