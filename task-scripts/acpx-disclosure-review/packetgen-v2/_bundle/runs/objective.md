# Objective: the Flows tab becomes Runs, one indented section per run

You are writing the task packet (not the implementation) for the change below. Facts as of 7249d314 on main; the source is unchanged since 04f8c309.

## What the operator said (2026-11-28, verbatim, about the /acpx opening screen)

> So Flows should be renamed Runs, but then organize it by a scrollable list where it is ONE workflow per section, each section is up to 8 lines, it provides all the metadata for that workflow run, and hitting enter gives more details
>
> The key point is providing nested infomation, indented, you know
>
> The previews should replace the executed path with a much longer table that is neatly organized rather than a scattered dense path
>
> then for agent turns, I think its fine as is but color code each workflow to give some visual distinction

The coordinator then proposed two lines per run, opening to eight on the selected one. The operator rejected it:

> Do you really think I want to see 10 runs when in my mind I hve only run 1
>
> and 2 lines, spiiritually very different from 8 lines, that conflicts with me choosing 8 lines

Earlier the same day he endorsed this about the same screen: "Right now Flows 75, 10 needs you, the section counts, the step rails, and the preview all ask for attention at once. The 75 runs can stay available as history. The opening screen doesn't need to announce the size of the archive."

Your packet covers the first two paragraphs of the first quote. The preview table and the Agent Turns colours are separate packets. Do not include them.

## The acceptance target

mock.txt is the list as it must read in his 66-column pane, generated from real runs. Every run is a section: one header line, then up to seven indented `label value` lines. The run started most recently is first.

## What the code shows

- The tab label is built in `LedgerState::render_tab_row` as `" Flows {flow_count} "`. `build_summary_spans` adds `N needs you` and the running count; the order label (`[grouped]`) comes from `FlowOrder::label`. `LedgerTab::Flows` is an enum variant used in views/acpx_modal.rs as well.
- The list is a `Vec<FlowListRow>` from `build_flow_rows`. In the default order (`FlowOrder::Grouped`) it emits `Header` rows for Waiting for input, Running and Recent outcomes, folds repeated finished runs and repeated waiting runs into groups (`build_flow_entries`, `expand_entry`, Space toggles), and draws each run as one line in `render_flow_row`: glyph, title, rail marks, executed count, state text, age. In the other two orders (`Recent`, `Name`) there are no section headers, and finished runs still fold.
- Indented lines under a run already exist: `FlowListRow::Continuation`, produced by `continuation_lines_for`. Today only the selected run gets them. They hold the inline preview lines when the modal supplied them (a pane narrower than 120 columns), otherwise the wrapped question and the executed path. `Continuation` rows are not selectable, so selection already moves run to run.
- Every fact in mock.txt is already in memory, in `RunSummary` (`flow_name`, `title`, `status`, `started_ms`, `updated_ms`, `finished_ms`, `current_node`, `waiting_on`, `status_detail`, `error`, `run_id`) or in the run's `RowExtra` (`rail`, `executed`, `agents`, `stalled`, `question`, `answers`, `flow_path`). The ledger does no I/O.
- The ledger's test module is about 1,700 lines (line 3122 to the end). The repository map lists every test by name and every assertion on rendered text, so you can see which tests assert what this change removes.

## Decisions made for the writer (the coordinator's picks; the operator may overrule each)

1. The tab label reads `Runs`, with no count. The `N needs you` and running counts leave the tab row. The Agent Turns label is unchanged. The enum variant `LedgerTab::Flows` keeps its name.
2. The default order is every run as its own section, newest started first, with no Waiting / Running / Recent header rows and no folding of repeated runs. The existing grouped order and its folding stay reachable with the sort key and draw as they do today.
3. A section's header line: status glyph, workflow name, then the state word and age right-aligned. No rail marks, executed count, path or question on that line.
4. A section's indented lines, in this order, each omitted when its value is absent, cut to seven: `asks` (the question of an unanswered waiting run) or `error` (a failed or cancelled run's error or status detail) or `answered` (the recorded choice); `title` (when it differs from the workflow name); `at` (waiting or current node, then how many of the flow's nodes have run, from `rail`); `agent`; `started` (when it started and how long it ran); `flow` (the file name of `flow_path`); `run` (the run id). The label column is eight characters wide after a four-space indent. A value longer than the row is cut with `…`; it does not wrap.
5. Every run shows its section, selected or not. The selected run's header keeps today's highlight. In a pane narrower than 120 columns the selected run's inline preview lines follow its section lines, as they follow the run line today.
6. Scrolling keeps the whole selected section in view when it fits the list height.

## Fit the packet to one worker

Two earlier workers on this same file returned edit lists of 3,095 and 4,974 lines (494 s and 553 s), and both landed. Every OLD block a worker replaces is quoted in full, so replacing a function costs its length twice. Write one packet for the whole change when its edit list stays under about 4,000 lines. Only if it cannot, write the first slice that can land on its own with the whole test module passing, and list the slices that remain. Two rules keep the edit list small:

- A test that fails only because the default order changed is fixed by one line selecting the grouped order at its start. List those tests by name in the task text as a coordinator follow-up; the coordinator makes that edit. Do not attach them.
- A test that asserts text this slice removes in every order is attached whole and edited by the worker.

## Rules for this packet, from the earlier runs

- Where the objective and the code settle a choice, state the choice. Do not write alternatives ("X or Y") in the task text. A choice they do not settle goes under QUESTIONS.
- New tests assert complete rendered rows from `row_text`, not separate `contains` checks for a label and a value.
- A fixture detail the worker needs and the excerpts show is quoted in the task text.
