# sanctions-source-un

Reads the United Nations Security Council Consolidated List in its XML format in one streaming pass.

| Constructor | List id | Publication |
| --- | --- | --- |
| `UnSource::new()` | `un-sc` | `consolidated.xml`, the English XML of the consolidated list |

`sanction`, United Nations, free reuse with attribution. Fetching is the caller's job; `info().url` is the download URL.

## Mapping

| UN | Entry |
| --- | --- |
| `CONSOLIDATED_LIST/@dateGenerated` | `Publication::published` (its date part) |
| `REFERENCE_NUMBER` | entry id (`un-sc:QDi.001`); a record without it is skipped |
| `LISTED_ON` (`YYYY-MM-DD`, a few with a zone offset such as `2015-07-01-04:00`) | `since`, the date part |
| `INDIVIDUALS/INDIVIDUAL`, `ENTITIES/ENTITY` | `person`, `organization` |
| `FIRST_NAME` `SECOND_NAME` `THIRD_NAME` `FOURTH_NAME` | the primary name, the non-empty parts joined by spaces |
| `NAME_ORIGINAL_SCRIPT` | an alias |
| `INDIVIDUAL_ALIAS`, `ENTITY_ALIAS` | names: `QUALITY` `Low` → weak, anything else (`Good`, `a.k.a.`, `f.k.a.`) → alias; an `ALIAS_NAME` with `;` is split into several aliases |
| `UN_LIST_TYPE` | the programme, such as `Al-Qaida` or `DPRK` |
| `COMMENTS1` and address `NOTE` | identifiers found in running text: tokens with `@` as email addresses, an uppercase 8 or 11 character code within three words after `SWIFT`, `SWIFT/BIC` or `BIC`, seven digits within three words after `IMO` |

`REFERENCE_NUMBER` is the permanent reference the Security Council uses in its press releases and narrative summaries; `DATAID` is an internal key and is not used.

The list has no identifier fields; a handful of comments name an email address, a SWIFT code or an IMO number. Only those labelled patterns are taken. Several comments give IMO company numbers of shipping companies, which fail the ship check digit and are dropped; one that passes by chance is kept.

Skipped: identifiers that fail normalization (counted in `skipped_identifiers`), records without a `REFERENCE_NUMBER`, without any name or identifier, or repeating a `REFERENCE_NUMBER` already seen (counted in `skipped_records`; the first record with an id is kept).

Dropped: countries (`NATIONALITY`, addresses and places of birth carry country names, not codes, so they are not mapped), dates and places of birth, addresses, identity documents (passports and national identification numbers), titles, designations, gender, the dates of later amendments and the rest of the comments. The list gives no per-entry page, so `link` stays empty. The list has no vessel type: ships appear as entities.

On the 2026-11-22 publication: 1 007 entries (733 individuals, 274 entities), none skipped; 15 email addresses, 5 BIC codes, 2 IMO numbers; 15 IMO company numbers dropped. All 1 007 entries carry `since`. The parse peaks at about 3 MB resident memory over the 2 MB file.

## Limits

`MAX_ENTRIES` (50 000) entries, nesting depth 64, 64 KiB of text per element, 1 000 aliases, notes and identifiers per entry. Exceeding the entry limit returns `TooManyEntries`, deep nesting returns `Malformed`; longer text and further items are cut.

## Tests

`fixtures/consolidated.xml` holds invented records in the publisher's format, including escaped `&amp;` and `&apos;`, empty elements, aliases of every quality, a `;`-separated alias, identifiers in comments and an address note, and records to skip. It runs through the conformance suite and is checked field by field; the comment scanner has its own cases. `mise run network` downloads the live publication with `curl` and checks its counts; `SANCTIONS_UN_FILE=<path> cargo test -p sanctions-source-un -- --ignored local_copy` reads a saved copy.
