
## 2026-11-26: dojo back in the check task

- `mise run check` ends with `mise run dojo` again. The task runs an installed `dojo`, else the `../dojo` checkout, and otherwise prints that it skipped, so CI stays green until peleda-app/dojo is published and the rule SHARED-GATE (AGT-7) is met locally.
