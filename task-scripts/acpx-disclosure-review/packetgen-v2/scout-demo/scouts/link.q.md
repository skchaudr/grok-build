Question (link): what ties a turn on the Agent Turns tab to the workflow run that started it?

Report:
1. The id fields a turn's record carries, and where each is parsed.
2. What a workflow run's on-disk bundle records about agent sessions: the file names and the JSON keys. Every place in the code that reads those keys, and for each, which keys it reads and which it leaves unread.
3. The struct that carries extra per-run facts from the modal into the list state: its name, every field, where it is built, where it is handed to the list state, and any limit or cache on how many runs get one.
4. Where a run's workflow name is held.
5. Whether anything in the list state connects a turn to a run today.
6. If the real data is readable (the session records and the run bundles under the home directory), report counts only, never contents: how many session bindings exist across how many runs, and how many of them name a session record that exists.
