# sanctions-source-csl

Reads the Consolidated Screening List JSON published by the US International Trade Administration in one streaming pass. The file merges the export control lists of the Departments of Commerce and State with OFAC's lists; this source takes the former and leaves the OFAC records to `sanctions-source-ofac`, which reads them from OFAC's own publication.

| Constructor | List id | Publication |
| --- | --- | --- |
| `CslSource::new()` | `us-csl` | `consolidated.json` from `data.trade.gov` |

`export_control` for every list, ITAR debarment included (it denies defence exports, which is export control rather than procurement exclusion), public domain as a work of the US government. Fetching is the caller's job; `info().url` is the download URL.

## Streaming

The top-level object is walked with a `serde_json` visitor, and its `results` array is visited one element at a time: each record is deserialized, mapped and handed to the sink before the next is read. Unknown fields are skipped without being kept. Before the JSON parser sees the input, a guard checks that it is UTF-8 and that no string is longer than 64 KiB, so even a hostile file never makes the parser buffer more than one bounded string. Errors name a line and column or a byte offset, never record content; a sink error is returned unchanged.

## Mapping

| CSL | Entry |
| --- | --- |
| `sources_used[].source_last_updated` (or `last_imported`) | `Publication::published`: the newest date among the non-OFAC lists, `YYYY-MM-DD`; `None` without `sources_used` |
| `results[].source` | records of OFAC lists (any `source` naming the `Treasury Department` or `OFAC`) are not taken and not counted. every list, ITAR Debarred (DTC) included, → `export_control`. The `source` itself becomes a programme |
| `id` | entry id (`us-csl:` and the publisher's hash); an id outside the entry id alphabet or longer than 64 bytes becomes `h:` and 16 hex digits of its FNV-1a hash, stable across publications. A record without an id, or repeating one already seen, is skipped |
| `type` | `Individual` → `person`, `Entity` → `organization`, `Vessel` → `vessel`, `Aircraft` → `aircraft`, else `unknown` |
| `name` | primary name |
| `alt_names` (a list, a single string or `null`) | aliases; each value is also split on `;`, which the list uses to join several names |
| `addresses[].country`, `country`, `nationalities`, `citizenships` | countries: two-letter codes as written (`UK` → `GB`) and the few spelled-out names the list uses (`turkiye`, `people's republic of china (prc)`, `dprk`); other values (`crimea (occupied)`, empty) are dropped silently |
| `ids[]` by `type` | `Email Address` → email, `Website` → domain (shared platforms are refused by `Identifier::domain`), `SWIFT/BIC` → BIC, `Vessel Registration Identification` → IMO, `Digital Currency Address - …` → crypto; other types are ignored, values that fail normalization are counted in `skipped_identifiers` |
| `programs` | programmes, as written |
| `start_date` (`YYYY-MM-DD`, once the US `M/D/YYYY`) | `since` |

A name longer than 256 characters is cut before its first `, ` or `. `: the list writes a few government bodies as a name followed by a description of what the listing covers (`Ministry of …, including the Armed Forces …`).

Dropped: entity numbers, titles, street addresses, cities and postal codes, dates and places of birth, Federal Register notices, end dates, standard orders, licence requirements and policies, vessel details, remarks and the source URLs. `source_list_url` and `source_information_url` point at a list's page, the same for every record of that list, so `link` stays empty.

On the 2026-11-23 file (26 301 records, 34 MB): 6 213 entries (Entity List 3 419, Denied Persons List 1 596, ITAR Debarred 801, Unverified List 222, Nonproliferation Sanctions 105, Military End User List 70), all 6 213 `export_control`; 20 088 OFAC records not taken. None of the non-OFAC lists carries `type` or `ids`, so every entry is `unknown` and the source contributes names and countries only; no record or identifier skipped. 5 408 entries carry a country. 5 037 entries carry `since` (Entity List 3 266 of 3 419, Denied Persons List all 1 596, Nonproliferation Sanctions 105, Military End User List 70; ITAR Debarred and the Unverified List give no start date). Without `ids` the file adds no LEI or registration number. The parse peaks at under 5 MB resident memory.

## Limits

`MAX_ENTRIES` (100 000) entries, 64 KiB per JSON string, 1 000 values per list field of a record (aliases, addresses, ids, programmes, nationalities, citizenships), 1 000 names and countries per entry, JSON nesting depth 128. Exceeding the entry limit returns `TooManyEntries`; a longer string or deeper nesting returns `Malformed`; extra list values are read and dropped.

## Tests

`fixtures/consolidated.json` holds invented records in the publisher's format (an Entity List organization with semicolon-joined aliases, spelled-out and `UK` countries, a website, an email and a shared-platform page; an ITAR debarred person; an OFAC record that is not taken; a record with nothing usable; a long descriptive name with an id that needs deriving; a vessel with valid and invalid identifiers; a duplicate id), run through the conformance suite and checked field by field. Other tests cover non-CSL documents, invalid UTF-8, overlong strings, trailing data, read and sink errors. `mise run network` downloads the live publication with `curl` and prints counts by list, category and identifier kind.
