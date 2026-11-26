# sanctions-index-memory

A snapshot held in memory.

- Exact keys go through the snapshot's `RangeTable`.
- Approximate names go through an inverted token index over primary and alias names of at least two tokens. Candidates are the names sharing a token, skipping tokens shared by more than `MAX_POSTING` (2 000) names. At most `MAX_CANDIDATES` (5 000) names are scored per query, and the best `MAX_MATCHES_PER_NAME` (20) are kept, one per entry, the best name of each.
- One-word query names are not ranked.

Immutable once built; build a new one for a new snapshot. It holds no entries of its own: approximate names are scored over the catalog's token index, and only matching entries are decoded for their ids. On the nine lists of 2026-11-23 (277 766 entries), `sanctions check` opens the snapshot, builds the catalog and range table and screens a message in about 1.9 s with a peak of about 390 MB resident.
