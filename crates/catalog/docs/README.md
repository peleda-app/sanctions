# sanctions-catalog

The open database view of a snapshot, for people and tools browsing the lists: lookup by id, search, filters, paging, and exports. It backs the web pages and `/v1/search` of `sanctions-server` and the `search`, `show` and `export` commands.

## Search

`Catalog::search(&Query)` takes free text and optional filters (list, category, entity kind, country, offset, limit up to 100).

- **Identifiers.** The text is tried as every kind of identifier: email (which also finds its domain and parent domains), domain or URL (and parent domains), LEI, BIC (and its head office), IMO, digital currency address, `scheme:number` registration. A bare number of at least 5 characters with 4 digits is looked up across every registration scheme, padded to 8 digits for UK company numbers. Linked identifiers are found too and marked.
- **Names.** Tokens as in `sanctions-names` (transliterated, legal forms and particles dropped). Candidates come from an inverted token index; a name is a result when it covers the query (`sanctions_names::coverage` of at least 0.86), so a one-word query finds every name with that word and misspellings within Jaro-Winkler reach still match. Ranked by 0.7 × coverage + 0.3 × two-way similarity; weak aliases rank slightly lower.
- Identifier results come first, then names by score, then id. With no text, every entry passing the filters in id order.
- Bounded: tokens with more than 5 000 names are skipped while a rarer token exists, at most 20 000 names are scored per query, queries are cut to 256 bytes.

This search is deliberately generous. Screening mail uses the strict rules of `sanctions-engine` instead.

## Export

Both take a catalog and a range of entry positions, so a server can stream an export in chunks. `write_jsonl` copies each entry's canonical JSON, one per line, without decoding. `write_csv` writes `CSV_HEADER` (when asked) and one row per entry; several values share a cell separated by ` | `, identifiers as `kind:value`, linked identifiers followed by `(source)`; cells starting with `=`, `+`, `-` or `@` are quoted.

## Memory

Entries are held as their canonical JSON in one buffer and decoded only for the page of results asked for, an entry lookup or an export. Beside it, all flat arrays without per-entry allocations: list, category, kind and countries per entry for filters; sorted 64-bit hashes of every identifier and registration number with the entry position (a hash collision could add a spurious identifier result, at odds of about one in 10^9 per query); an interned token table, names as token id runs and a token-to-names posting array. `get` binary-searches entries by id, decoding only the id of each probe.

`Catalog::open(bytes, key)` builds the catalog straight from sealed snapshot bytes through `Snapshot::open_each`, so the decoded snapshot is never held whole. `Catalog::new(snapshot)` builds from a decoded one.

`NameRef` gives other indexes an entry position and token slices; `id_at`, `kind_at` and `entry_at` read the rest. The in-memory screening index uses these instead of its own name index.
