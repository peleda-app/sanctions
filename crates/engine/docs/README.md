# sanctions-engine

Screens one mail: `Engine::check(direction, envelope, message)`.

1. Extract identifiers and display names (`sanctions-extract`).
2. Expand them: a domain also asks for its parents down to two labels (`a.b.example.org` → `b.example.org`, `example.org`), and a branch BIC also asks for its head office.
3. Look up every key: identifiers, plus exact name keys of display names. Then, if the index ranks names, search display names approximately at the policy's `min_similarity`.
4. Turn matches into hits with the location of every value that produced the key, then build the `Verdict` under the policy.

`Report` is the verdict (flattened in JSON), `truncated`, `approximate_names` and `screened` (identifiers plus names).

All index calls of one check share one deadline (`DEFAULT_DEADLINE`, 5 s). A failing or late index is an error (`EngineError::Index`), never a guessed `pass`. The host decides whether to deliver, hold or retry.
