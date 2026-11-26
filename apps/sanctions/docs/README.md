# sanctions (binary)

The only place that picks implementations: the eleven sources, the link registers, the in-memory and remote indexes, the catalog and the server.

| Command | What it does |
| --- | --- |
| `sanctions keygen --secret FILE` | writes a new ed25519 secret key (hex, mode 0600, never overwrites) and prints the public key |
| `sanctions update --out DIR [--secret FILE] [--only LIST]… [--input LIST=PATH]… [--keep N] [--no-link]` | downloads every list into `DIR/cache` (trying each of the source's `urls(today)`, or reading `--input` files), parses them, carries over lists that failed or were not selected from the previous snapshot, links entries to LEIs and websites from GLEIF and Wikidata (`--input gleif=ZIP` and `--input wikidata=CSV` read local copies; if linking fails, or with `--no-link`, the previous snapshot's links are kept), and writes `snapshot.sealed`, `history/<id>.sealed` (the last N, default 7), `deltas/<old id>.delta` from each kept snapshot to the new one, and `report.json` |
| `sanctions check MESSAGE --direction in\|out [--from A] [--rcpt B]… (--snapshot FILE [--public-key HEX] \| --remote URL) [--policy FILE]` | prints the report as JSON; `-` reads standard input |
| `sanctions serve --dir DIR [--listen ADDR] [--public-key HEX] [--token-file FILE] [--no-check] [--no-database] [--policy FILE] [--reload SECONDS]` | serves the web pages and the API from an `update` directory and reloads when `snapshot.sealed` changes (every 300 s by default); `--no-database` leaves out search, entry pages and exports |
| `sanctions search TEXT… --snapshot FILE [--list L] [--category C] [--kind K] [--country CC] [--limit N] [--json]` | searches by name or identifier, one result per line (`id`, category, name, what matched) or JSON |
| `sanctions show ID --snapshot FILE` | one entry and its list metadata as JSON |
| `sanctions export --snapshot FILE [--format csv\|jsonl]` | every entry to standard output |

A policy file is the JSON form of `Policy`; missing fields take the defaults.

## Measured on the 2026-11-23 publications

`update` over all nine lists: 277 766 entries (OFAC SDN 19 629, OFAC consolidated 486, EU 6 303, UK 6 453, Canada 5 781, UN 1 007, CSL 6 213, Companies House 115 198, BODACC 116 696), 525 417 keys, a 103 MB sealed snapshot, about 3 minutes mostly spent downloading the Companies House zip (472 MiB) and the BODACC export. Linking read 39 315 GLEIF relationships and 39 285 Wikidata items, fetched labels for 326 candidate items, and linked 325 entries (47 GLEIF, 335 Wikidata identifiers), rejecting 34 items whose labels named another company. Peak resident memory was about 810 MB then; after the compact catalog and streamed deltas an update carrying nine lists over and refreshing one, with three history snapshots, peaks at about 560 MB. Downloads try each URL up to three times and refuse answers other than `200` or with an empty body (EUR-Lex sometimes answers a bot challenge with an empty `202`). Annex IV adds 972 entries (855 domains, 850 emails, 954 registration numbers). `serve` holds about 213 MB and streams the sealed snapshot from `history/`; the CSV export of every entry (64 MB) streams in 0.7 s on loopback, the JSON lines export (103 MB, copied without decoding) in 0.03 s. `search` peaks at about 240 MB, `check` at about 390 MB. A run with unchanged lists keeps the snapshot.
