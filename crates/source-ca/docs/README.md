# sanctions-source-ca

Reads the Consolidated Canadian Autonomous Sanctions List published by Global Affairs Canada (persons, entities and ships listed under the Special Economic Measures Act and the Justice for Victims of Corrupt Foreign Officials Act) in one streaming pass.

| Constructor | List id | Publication |
| --- | --- | --- |
| `CaSource::new()` | `ca-sema` | `sema-lmes.xml` from `international.gc.ca` |

`sanction`, Open Government Licence – Canada. Fetching is the caller's job; `info().url` is the download URL.

## Mapping

Field elements are matched by their English name before the first `-` (`Country-Pays` → `Country`), so a change to the French half of a tag name does not break the mapping.

| Canadian list | Entry |
| --- | --- |
| none | `Publication::published` stays `None`: the file states no publication date |
| `Country`, `Schedule`, `Item` | entry id, see below |
| `EntityOrShip` with `ShipIMONumber` or `TitleOrShipType` | `vessel`, primary name |
| `EntityOrShip` alone | `organization`, primary name |
| `GivenName`, `LastName` | `person`, primary name `<given> <last>` |
| `Aliases` | alias names, see below; a one-word alias of a person (a variant of a single name part, such as a given name) is weak |
| `ShipIMONumber` | IMO identifier; surrounding spaces are ignored |
| `DateOfListing` (`YYYY-MM-DD`) | `since` |
| `Country` (English half, before ` / `) | programme, such as `Russia` or `Justice for Victims of Corrupt Foreign Officials Regulations (JVCFOR)` |

`Country` names the sanctions regime, not where the party lives, so it goes into `programs` and `countries` stays empty.

### Entry ids

The file has no id of its own. One is derived from the regime, the schedule and the item number: `ca-sema:russia/1-part1/94`, `ca-sema:myanmar-burma/part2/7`, `ca-sema:jvcfor/12`.

- The regime is the parenthesized all-capitals acronym of the English half when there is one (`JVCFOR`), else a slug of it: ASCII letters and digits lowercased, every other run of characters turned into one `-`.
- The schedule loses all whitespace and becomes a slug (`1, Part 1` and `1,Part 1 ` both give `1-part1`); a missing schedule is left out.
- The item is slugged too; a record without one is skipped and counted in `skipped_records`, as is an id longer than 64 bytes.
- If an id was already given out in the same publication, `-2`, `-3` … is appended in file order. Such ids depend on record order and may change between publications; the 2026-11-23 publication has no collision.

The ids are stable as long as Global Affairs Canada keeps a record's regime name, schedule and item number. A renamed regime or renumbered schedule gives new ids.

### Aliases

`Aliases` is free text. It is split on `;`, `,`, ` / ` and at labels such as `Russian:`, `Belarusian:`, `Arabic:`, `Cyrillic:` or `Former name:`, wherever they stand. A piece that is only a legal form (`LLC`, `Ltd`, `JSC`, `ООО`, `АО` and similar) is joined to the name before it (`Example Trading Co, LLC`), or dropped when there is none. A leading `and`, `or` or `also` and an unbalanced bracket are removed. Variant notation such as `Aleksandr or Alexander` inside one name is kept as written.

Dropped: dates of birth and ship build dates, titles and ship types (a ship type only decides `vessel`), schedule and item numbers beyond the id. The list gives no per-record page or identifier other than IMO numbers, so `link` stays empty and there are no LEIs or registration numbers.

On the 2026-11-23 publication: 5 781 entries (3 551 persons, 1 499 organizations, 731 vessels), 10 079 names, 731 IMO numbers; no record skipped and no identifier dropped; every entry has `since`. 19 regimes. The parse peaks at about 5 MB resident memory over the 3 MB file, including the test harness.

## Limits

`MAX_ENTRIES` (100 000) entries, nesting depth 64, 64 KiB of text per element, 1 000 names per entry. Exceeding the entry limit returns `TooManyEntries`; the others return `Malformed` or cut the value.

## Tests

`fixtures/sema-lmes.xml` holds invented records in the publisher's format (escaped `&amp;`, bilingual regime names, multi-value aliases with language labels and legal forms, a ship with an invalid IMO number and an invalid listing date, a regime with an acronym and no schedule, two records whose ids collide after normalization, a record without an item and one without names), run through the conformance suite and checked field by field. `mise run network` downloads the live publication with `curl` and checks its counts.
