Question (palette): which colours of the pager's `Theme` struct stay distinct from each other in every shipped theme?

Report:
1. Where the `Theme` struct is defined, and where each shipped theme assigns its fields (one constructor per theme).
2. Every `Color` field of `Theme`.
3. Every pair of fields that is assigned the same colour in at least one shipped theme: name the pair, the theme, and cite the two assignment lines. Resolve named constants to their RGB values before comparing.
4. The fields that are distinct from every other field in every shipped theme.
5. For the Tokyo Night theme and the grok-night theme, the RGB value of every field named in items 3 and 4.

You may run shell commands to tabulate this; give the exact command in a C line.
