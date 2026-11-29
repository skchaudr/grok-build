# Objective: Agent Turns rows are coloured by workflow

You are writing the task packet (not the implementation) for the change below. The source is checked out at 04f8c309.

## What the operator said (2026-11-28, verbatim, about the /acpx opening screen)

> then for agent turns, I think its fine as is but color code each workflow to give some visual distinction

## What the code and the data show

See scout-facts.md. Nothing else about the code is known to the coordinator.

## Decisions made for the writer (the coordinator's picks; the operator may overrule each)

1. A turn's workflow is the workflow name of the run whose session bindings name the turn's record id. When two runs name the same record, the run started latest wins.
2. The colour is a function of the workflow name alone, so the same workflow has the same colour on every row and on every launch. It is picked from a fixed palette of existing `Theme` colours by a hash of the name's bytes written out in the packet (no randomly seeded hasher). The palette has at least six colours, every pair of which the scout facts show to be distinct in every shipped theme, and contains none of the colours the row already uses for state.
3. The colour is applied to the row's title cell. The glyph, the other cells, the bold and the highlight background of the selected row stay as they are.
4. A turn with no known workflow is drawn exactly as today.
5. The per-run facts struct gains one field, added at the end, carrying the run's record ids. The list state does no I/O.

## Rules for this packet, from the earlier runs

- Every existing test that asserts text or style this change alters, or that builds a struct literal this change adds a field to without a `..` rest, is in your source list, whole, so the worker edits it instead of leaving it to the coordinator. If the scout facts count more such literals than your ranges cover, say how many are left and where, under QUESTIONS.
- Where the objective and the scout facts settle a choice, state the choice. Do not write alternatives ("X or Y") in the task text. A choice they do not settle goes under QUESTIONS.
- The new tests assert the complete expected value (the exact `Color` of a named cell), not that some colour is present.
- A fixture detail the worker needs and the excerpts show (how a test writes a run's session bindings, how a turn's record is built) is quoted in the task text.
