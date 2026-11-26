# Plan

Sanctions is an open database of official sanctions, export control and caution lists, and the tools to use it: a Rust library, a command line tool and an HTTP service. The same snapshot of every list serves three uses:

1. **Search and reference.** People look up a person, company, vessel or aircraft on the web at `sanctions.page` by name or by any identifier (company or tax number, LEI, website, email address, BIC, IMO number, digital currency address) and see every field the publisher gives, with provenance.
2. **Data.** Tools query a JSON API, or download every entry as CSV or JSON lines, or follow signed snapshots and daily deltas.
3. **Screening.** A mail server hands over the envelope and the message of an incoming or outgoing mail and gets back a verdict: the list entries that matched, what matched them, how strongly, and an action (`pass`, `tag`, `hold`). It does not receive, deliver or store mail and does not decide anything on its own; the operator configures what each kind of hit means. Against the hosted service, a k-anonymity range API means the service never learns which address was checked.

Mail was the first use and shaped the identifier model, but nothing in the lists, the snapshot or the catalog is specific to mail: the engine and extraction are one consumer among others.

Licensed `MIT OR Apache-2.0`.

## Principles

- **A reference and screening aid, not a legal opinion.** Every result and hit names the list, the entry, the field that matched and the publication it came from. The operator decides; defaults hold or tag, never reject or delete.
- **Open by default.** Every entry is public data from a public publication: the database, its search, its API and its exports are free to use, with the publishers' licences in `NOTICE` and on `/lists`.
- **Published versus linked.** Identifiers the publisher gives are kept apart from identifiers linked from open registers (GLEIF, Wikidata). Linked ones are shown with their source, found by search, and never hold mail.
- **Exact beats fuzzy.** Identifiers (email addresses, domains, digital currency addresses, BIC codes, IMO numbers) match exactly and can hold mail automatically. Names match approximately and only ever tag for review.
- **Category over list.** Every entry carries a category (`sanction`, `export_control`, `debarment`, `insolvency`). Policy maps category, direction and match strength to an action; adding a list never changes what an existing category does.
- **Official sources only.** Lists come from governments and international organizations, with the publication date and URL kept for every snapshot. No investigative reporting, no scraped lists, no "suspected" tags. Removal from a list removes the entry in the next snapshot.
- **The client keeps its mail.** Locally, nothing leaves the machine. Against the hosted service, a client sends only a short hash prefix and compares full hashes itself.
- **Runs on weak hardware.** A compiled snapshot of every list fits in tens of megabytes. Source files of a hundred megabytes and more are parsed as streams, never loaded whole. Every index has a cap.
- **Never log content.** Logs, metrics and traces carry list ids, entry ids, categories, counts and timings, never addresses, names, subjects, bodies or search queries.

## Categories

| Category | Meaning | Default outgoing | Default incoming |
| --- | --- | --- | --- |
| `sanction` | asset freeze or prohibition of dealings | `hold` on an exact hit, `tag` on a name | `tag` on an exact hit, nothing on a name |
| `export_control` | goods, software or technology need a licence or are denied | `hold` on an exact hit, `tag` on a name | `tag` on an exact hit, nothing on a name |
| `debarment` | excluded from public procurement or development bank projects | `tag` | `tag` on an exact hit, nothing on a name |
| `insolvency` | insolvency, liquidation or administration of a legal entity | `tag` | `tag` on an exact hit, nothing on a name |

`insolvency` holds legal entities only. Personal insolvency of natural persons, sole traders included, is not collected. Hits on linked identifiers take the name column for every category.

## Sources

Russian and Chinese lists (counter-sanctions, anti-sanctions lists) are out of scope. Russian, Belarusian, Iranian and other entities on the lists below stay in.

### Phase 2: sanctions

| List id | Publisher | Format | License | Identifiers besides names |
| --- | --- | --- | --- | --- |
| `us-ofac-sdn` | US Treasury, OFAC: Specially Designated Nationals | advanced XML from the Sanctions List Service | public domain | email (~370), website (~1300), digital currency (~700), SWIFT/BIC (~230), vessel IMO |
| `us-ofac-cons` | US Treasury, OFAC: non-SDN consolidated lists | advanced XML | public domain | as above |
| `eu-fsf` | European Commission: consolidated financial sanctions | FSF XML 1.1, public token URL | reuse permitted (Commission Decision 2011/833/EU) | email (~570) and website (~620) in address contact info, a few BIC and IMO |
| `uk-fcdo` | UK FCDO: UK Sanctions List (the single UK list since OFSI's list closed in January 2026) | XML | Open Government Licence v3.0 | email (~740), website (~900), IMO |
| `ca-sema` | Global Affairs Canada: consolidated autonomous sanctions (SEMA and JVCFOA) | XML | Open Government Licence – Canada | names, IMO (~730); no publication date, no stable ids (derived from regime, schedule and item) |
| `un-sc` | UN Security Council consolidated list | XML | UN terms, free reuse | names; a few emails, BIC and IMO taken from labelled comments |

Later: Switzerland (SECO), Australia (DFAT), Japan (MOF), Norway, New Zealand.

### Phase 6: export control and caution lists

| List id | Publisher | Category | Status and notes |
| --- | --- | --- | --- |
| `us-csl` | US trade.gov Consolidated Screening List | `export_control` | done: BIS Entity List, Unverified List, Military End-User List, Denied Persons, State Department ITAR debarred and nonproliferation lists; public domain. Entries already on OFAC lists are skipped |
| `uk-ch-insolvency` | UK Companies House, Free Company Data Product | `insolvency` | done: monthly zip (472 MiB, streamed); companies in liquidation, administration, receivership or voluntary arrangement; company numbers, previous names; OGL v3.0 |
| `fr-bodacc` | DILA, BODACC collective proceedings | `insolvency` | done: opendatasoft export of the last 18 months of collective proceedings (gzip, about 52 MB); legal entities whose latest judgment opens or continues a proceeding, and liquidations closed for insufficient assets in the last 183 days; SIREN, judgment, opening date, notice link; Licence Ouverte 2.0 |
| `eu-833-annex-iv` | EU Regulation 833/2014, Annex IV | `export_control` | done: entities supporting Russia's military and industrial complex, including suppliers in third countries; parsed from the latest consolidated HTML on EUR-Lex (ELI `eli/reg/2014/833/eng`, about 10 MB, streamed); names, local names and aliases, countries from addresses, websites, emails, registration numbers (INN, OGRN, national registers), listing dates; fails below 100 rows or when the page is cut short; 972 entries on 2026-11-23; CC BY 4.0 (Commission Decision 2011/833/EU) |
| `jp-meti-eul` | Japan METI End User List | `export_control` | blocked: every meti.go.jp URL sits behind a bot challenge (403 or an empty `202` challenge to scripts), and the English list is a PDF (835 entities, revision of 2025-09-29). Needs a file METI lets clients fetch, or a manual `--input` |
| `wb-debarred` | World Bank debarred firms and individuals | `debarment` | done: JSON from the API gateway behind the procurement page (public apikey header the page itself uses, about 1.7 MB, 1 530 entries on 2026-11-23, of which 671 cross-debarments from ADB, IDB, EBRD and AfDB); aliases and registration numbers from the notes, start date; periods already ended are dropped. The list is not in the World Bank Data Catalog, so the World Bank Group Terms and Conditions apply: non-commercial use with attribution. Enabled because the database is free and non-commercial; the terms also ask for consent to derivative works, which a request to the World Bank should settle |

Insolvency registers carry company names and registration numbers, not domains. `sanctions-link` adds LEIs from GLEIF (CC0) and official websites from Wikidata (CC0) where a register number, LEI or BIC of the entry is recorded there and the Wikidata label names the same company; the rest is found by name and number only. Coverage is partial: Wikidata knows notable companies, not most small ones in liquidation.

The Common High Priority Items list (HS codes the EU, US, UK and Japan watch for diversion to Russia) is not a list of parties; it becomes a content signal: HS codes from the list found in invoices and order documents attached to outgoing mail.

### Open registers used for links

| Register | Licence | Used for |
| --- | --- | --- |
| GLEIF BIC-to-LEI relationship file | CC0 | LEI of a listed BIC and back |
| Wikidata (SPARQL) | CC0 | official websites and identifiers of items sharing an LEI, UK company number, SIREN or BIC with an entry, checked by name |

### Not bundled

- **OpenSanctions** data is CC BY-NC. It is never imported into the repository or the hosted snapshots; a deployment with its own licence may add it as an external source.
- **Ukrainian lists** (War & Sanctions portal of the Defence Intelligence of Ukraine, NACP lists): useful, licence unclear. Off until the terms are checked.
- **Ownership** (OFAC's 50 percent rule, EU control criteria): entities owned or controlled by listed parties are not themselves listed and cannot be found without commercial ownership data. The README says so.

## What is matched

| Where | What | Identifier kinds |
| --- | --- | --- |
| envelope | `MAIL FROM`, every `RCPT TO` | email, domain |
| headers | `From`, `Sender`, `Reply-To`, `To`, `Cc`, `Bcc` (outgoing) | email, domain, display name |
| connection | client IP of incoming mail | country (comprehensively sanctioned jurisdictions) |
| body and text attachments | addresses, links, signatures | email, domain, digital currency address, BIC, IBAN country and bank, IMO number, organization name |

Direction matters: outgoing mail is where providing funds, goods or services happens, so outgoing exact hits hold by default; incoming mail is tagged.

## Identifiers and keys

Every identifier is normalized before it is indexed or hashed, the same way on both sides:

| Kind | Normalized form |
| --- | --- |
| `email` | trimmed, lowercased, domain in IDNA ASCII form; local part kept otherwise |
| `domain` | host only (no scheme, port, path or trailing dot), lowercased, IDNA ASCII, leading `www.` removed; a domain also matches its subdomains |
| `crypto` | the address alone, without the chain; `0x` hex and bech32 addresses lowercased, other encodings kept as written |
| `bic` | uppercase without spaces; 8 characters, or 11 unless the branch is `XXX`; an 11-character BIC also matches its 8-character head office |
| `imo` | the 7 digits, check digit verified |
| `lei` | 20 characters uppercase, ISO 7064 MOD 97-10 check digits verified |
| `registration` | `scheme:NUMBER`: scheme is a country code and a register (`gb-crn`, `fr-siren`, `ru-ogrn`, `ru-inn`, `xx-reg`, `xx-tax`), number uppercase without separators, with per-scheme checks (UK numbers padded to 8, SIRET cut to the SIREN) |
| `name` | phase 4: Unicode normalized, transliterated to Latin, case folded, tokens sorted |

A key is `SHA-256(kind || 0x00 || normalized)`. Its first 16 bits pick one of 65 536 range buckets.

## Hosted service

```
   lists ──update──▶ snapshot (all entries, keys, links, provenance) ──sign──▶ /v1/snapshot, /v1/delta/{from}
                                    │
                                    ├──────────────▶ /v1/range/{4 hex}  (k-anonymity buckets)
                                    │
                                    └──catalog────▶ /, /search, /entry/{id}, /v1/search, /v1/entries/{id}, /v1/export.{csv,jsonl}
```

- **Web pages.** Search by name or identifier, filter by category, kind, list and country, open an entry to see every field, linked identifiers with their source, and the list's publisher, date and licence. Server-rendered HTML without scripts.
- **Search API and exports.** The same search as JSON; one entry by id; every entry as CSV or JSON lines, streamed.
- **Snapshot mode.** A client downloads the signed snapshot (ed25519, key pinned in the client) and daily deltas, and matches locally. Names match approximately only in this mode.
- **Range mode.** A client sends the first 4 hex characters of a key and gets every key in that bucket with its entry ids and categories, then compares full keys itself. Each bucket covers a vast number of possible addresses, so the server cannot tell which one was asked about; responses are padded to a fixed number of records so their size reveals nothing either. Clients batch lookups for one message into one request.
- Searches reach the server in the clear; the service keeps no query logs beyond aggregate counts, and the API page points private screening to range mode.
- Exact name keys (normalized, tokens sorted) also work in range mode; they catch reordering, case and diacritics, not misspellings.

## Verdict

- **Hit:** entry id, list id, category, entity kind, identifier kind, where it was found (envelope, header, body), strength (`exact` or a name similarity between 0 and 1).
- **Action:** the most severe action any hit maps to under the policy: `pass`, `tag` or `hold`.
- **Provenance:** for every list that produced a hit, the publication date and URL of the snapshot used.

Hosts that tag add `X-Sanctions-Status` and `X-Sanctions-Hits` (list and entry ids only).

## Architecture

```
          SMTP server, sidecar caller or CLI
                     │ direction + envelope + message
                     ▼
  ┌───────────────────────────────────────────────┐
  │ engine: extract → match → policy → verdict    │
  └───────────────────────────────────────────────┘
        │                  │                 │
        ▼                  ▼                 ▼
   extract            index (dyn Index)    policy
   envelope, headers, snapshot in memory   category × direction ×
   body, attachments  or remote range API  strength → action
                           ▲
                           │
   update: sources (dyn Source) → snapshot builder → signed snapshot, deltas, range files
```

## Modules

Same rules as Pellet: contract crates hold traits and their types only; implementations are `<contract>-<kind>` and never depend on each other; only `apps/sanctions` picks implementations.

| Crate | Kind | Job |
| --- | --- | --- |
| `sanctions-core` | data | list and entry ids, categories, entities, identifiers and their normalization, keys, hits, actions, policy, verdicts |
| `sanctions-source` | contract | stream one publication of a list into entries |
| `sanctions-source-ofac` | implementation | OFAC advanced XML (SDN and consolidated) |
| `sanctions-source-eu` | implementation | EU FSF XML |
| `sanctions-source-uk` | implementation | UK Sanctions List XML |
| `sanctions-source-ca` | implementation | Canada SEMA XML |
| `sanctions-source-un` | implementation | UN Security Council XML |
| `sanctions-source-csl` | implementation | US Consolidated Screening List JSON |
| `sanctions-source-uk-ch` | implementation | UK Companies House bulk CSV: companies in insolvency |
| `sanctions-source-bodacc` | implementation | French BODACC collective proceedings |
| `sanctions-link` | library | LEIs and websites from GLEIF and Wikidata, checked by name; no I/O |
| `sanctions-catalog` | library | the open database: lookup, search, filters, CSV and JSON lines export |
| `sanctions-snapshot` | library | snapshot format: entries, keys, provenance, deltas, ed25519 signatures, range buckets |
| `sanctions-index` | contract | look up keys and names |
| `sanctions-index-memory` | implementation | a snapshot in memory: sorted key table, name index |
| `sanctions-index-remote` | implementation | the range API over HTTP with a bounded cache and deadlines |
| `sanctions-names` | library | name normalization, transliteration, tokenization, similarity; no I/O |
| `sanctions-extract` | library | identifiers and names from an envelope and a MIME message; no I/O |
| `sanctions-engine` | library | extract, look up, apply policy, build the verdict |
| `sanctions-server` | library | web pages and HTTP API: search, entries, exports, check, snapshot, delta, range, health |
| `sanctions` (`apps/sanctions`) | binary | config, composition, `update`, `check`, `serve`, `search`, `show`, `export` |

## Budget

| Resource | Target |
| --- | --- |
| Snapshot | under 30 MB for the sanctions and export control lists. Measured on 2026-11-23: 103 MB sealed for all nine lists (277 766 entries, 525 417 keys); with Annex IV, ten lists and 278 738 entries, of which the two insolvency registers are 232 000 entries |
| Resident memory | under 60 MB serving checks from the sanctions lists; `update` streams sources and stays under 100 MB. Measured on 2026-11-23 with all nine lists: each source parse peaks at 3–60 MB; `serve` holds about 213 MB, `check` peaks at about 390 MB, `search` at about 240 MB; `update` peaks at about 560 MB (it holds the previous and the new snapshot as `Entry` values while lists are carried over and links reused; deltas merge each kept history snapshot as a stream with `Snapshot::delta_from_sealed`, and the body is serialized once for id and seal). Readers open the sealed bytes straight into the catalog (`Snapshot::open_each`): entries stay as canonical JSON in one buffer (131 MB for the whole snapshot, 86 allocations) and are decoded per result; filters, identifier hashes, the name token index and the range table (49 MB) are flat arrays. `serve` streams `/v1/snapshot` from `history/<id>.sealed` instead of holding it. Open: `update` could carry lists over from the catalog form instead of `Entry` values, and a sanctions-only snapshot for weak hosts that only screen mail |
| CPU | under a millisecond of lookups per message, excluding parsing and network waits |
| Range response | one bucket, padded, under 4 KB |

## Work plan

1. **Core and contracts** (done). `sanctions-core` with ids, categories, entities, identifiers and their normalization, keys and buckets, hits, policy and verdicts; `sanctions-source` with the `Source` trait and its conformance suite.
2. **Sanctions lists** (done). OFAC SDN and consolidated, EU, UK, Canada and UN, each with hand-written fixtures and an `#[ignore]`d live test. `sanctions update` writes a snapshot of all six and a per-list report.
3. **Snapshot and index** (done). `sanctions-snapshot` (canonical format, provenance, ed25519 signatures, deltas, range buckets), `sanctions-index` and `index-memory`.
4. **Extraction, names and engine** (done). `sanctions-extract`, `sanctions-names`, `sanctions-engine`, `sanctions check`.
5. **Hosted service** (code done, not deployed). `sanctions-server`, `index-remote`, `sanctions serve`. Left: deploying `sanctions.page` (an installer like the favicons one), pinning the production public key in clients.
6. **Export control and caution lists.** Done: `us-csl`, `uk-ch-insolvency`, `fr-bodacc`, LEIs and registration numbers from the sanctions lists, links from GLEIF and Wikidata. Left: EU Regulation 833/2014 Annex IV from EUR-Lex, Japan METI End User List, World Bank debarment, Common High Priority Items in attachments.
7. **Tuning.** First pass done on the 2026-11 lists (see decisions on names). Left: a measured false-positive rate over a large set of invented and public non-listed names, and per-entity-kind thresholds.
8. **Open database** (first pass done). `sanctions-catalog`, web pages, `/v1/search`, `/v1/entries`, exports, `search`/`show`/`export` commands. Left: per-list pages, change history of an entry across snapshots, more insolvency registers where bulk data is open, rate limits at the deployment's proxy.

## Decisions

- **Readers keep entries as JSON.** The catalog stores each entry's canonical JSON in one buffer and decodes only what a page, lookup or export needs; filters and indexes are flat arrays and 64-bit hashes. Decoding a page costs microseconds; holding 278 000 decoded entries cost about 250 MB in five million allocations. JSON lines exports copy the buffer.
- **Non-commercial terms are acceptable.** The database is free and non-commercial, so a list published for non-commercial reuse with attribution (World Bank debarments) is included; a commercial deployment must drop such lists. Scripts never get past bot challenges: METI stays out until its file can be fetched normally.
- **Registration numbers are normalized in core.** `sanctions_core::registration_in(country, register, raw)` and `russian_number` serve every source, so a number reads the same whichever list publishes it.

- **Host protocols:** the library and the HTTP API. A mail server that already calls Pellet calls Sanctions the same way: one request per message with envelope fields in the query.
- **Range prefix:** 16 bits. With a few hundred thousand keys a bucket holds a handful of them, and padding keeps every response the same size.
- **Shared hosts are never domains.** Lists give websites on social networks, messengers, hosting platforms and archives (vk.com, t.me, sites.google.com…) and some free mail providers. Matching those would hold every mail mentioning them, so `Identifier::domain` refuses `SHARED_HOSTS` and their subdomains for every source at once.
- **Names never hold mail, and need two words.** Name hits, exact name keys included, use the approximate column of the policy. A name needs two distinct tokens for an exact key or approximate ranking. Similarity is the lower of both Monge-Elkan directions, so a short name inside a longer listed name scores low. On the 2026-11 lists this cut "Mohammed Ali" from 20 hits to 8 and "Maria Garcia" to none. The remaining hits are real homonyms, so by default name hits on incoming mail are ignored and on outgoing mail tagged.
- **No verdict without the lists.** A failing or late index is an error for the host to handle (`503` from the API), never a silent `pass`.
- **Range buckets are served from memory**, not from 65 536 static files, so an update is one file swap. Static export can come later for a CDN.
- **Deltas** are kept from each of the last 7 snapshots (`update --keep`) to the current one, so a client a week behind needs one download.
- **Lists that fail to download keep their previous copy** in the new snapshot, with their old publication date in the metadata.
- **ITAR debarment is export control**, not `debarment`: it denies defence exports. `debarment` stays for procurement and development bank exclusions.
- **An open database first.** The snapshot is the product; screening mail is one consumer. Web search, API and exports serve the same catalog, so what a person sees on an entry page is exactly what screening matches against.
- **Search is generous, screening is strict.** The catalog finds every name containing the words typed and looks numbers up across registers; the engine keeps its two-word, two-way rules. One snapshot, two thresholds.
- **Links are checked and marked.** Wikidata links count only when a label names the same company (a live check found a Romanian bank's BIC on a power utility's item). Linked identifiers never hold mail and are shown with their source.
- **Insolvency is a state, not a history.** Companies House gives the current status; BODACC gives notices, so a company stays while its latest judgment keeps a proceeding open, leaves under a continuation plan or a favourable closure, and stays 183 days after a closure for insufficient assets.
- **Searches are not private.** They travel in the clear to the server, which does not log them; private screening uses the range API or the snapshot.
