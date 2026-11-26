# sanctions-source-wb

Reads the World Bank listing of debarred and cross-debarred firms and individuals (Table 1 of the procurement page `worldbank.org/en/projects-operations/procurement/debarred-firms`) in one streaming pass.

| Constructor | List id | Publication |
| --- | --- | --- |
| `WbSource::new()` | `wb-debarred` | JSON from `apigwext.worldbank.org/dvsvc/v1.0/json/APPLICATION/ADOBE_EXPRNCE_MGR/FIRM/SANCTIONED_FIRM` |

The World Bank publishes no download of the list. Its page fills the table from this API gateway endpoint (refreshed every few hours) and builds its "Excel" export in the browser from the same JSON. The gateway answers 401 without an `apikey` header; the key is the one the World Bank embeds in the page's own script for anonymous visitors, and `headers()` returns it. If the World Bank rotates it, downloads fail with 401 until the constant is updated.

Every entry is `debarment`. Fetching is the caller's job: `info().url` is the endpoint and `headers()` the header to send with it.

## Terms

The list is not in the World Bank Data Catalog, so the dataset terms (CC BY 4.0) do not cover it; the page falls under the general World Bank Group Terms and Conditions, which allow non-commercial use with attribution ("The World Bank Group authorizes the use of this material subject to the terms and conditions on its website") and no derivative or commercial use without consent. `info().license` says so. Sanctions includes it because the database is free and non-commercial; a commercial deployment must leave it out.

## Streaming

The top-level object is walked with a `serde_json` visitor down to `response.ZPROCSUPP`, which is visited one record at a time: each record is deserialized, mapped and handed to the sink before the next is read. Unknown fields are skipped. A guard in front of the JSON parser checks UTF-8 and caps every string at 64 KiB. Errors name a line and column or a byte offset, never record content; a sink error is returned unchanged.

## Mapping

| Listing | Entry |
| --- | --- |
| `LAST_REFRESH_DATE` (else `UPD_DATE`) | `Publication::published`: the newest date among the records, `YYYY-MM-DD` |
| `DEBAR_TO_DATE` | a record whose ineligibility ended before its own refresh date (the end date is the last day of ineligibility) is left out and not counted; `2999-12-31` means ongoing or permanent |
| `SUPP_ID` | entry id (`wb-debarred:` and the number); a record without one, or repeating one already seen, is skipped |
| `SUPP_TYPE_CODE` | `I` → `person`, `F` and `C` → `organization`, else (`U`) `unknown` |
| `SUPP_NAME` | primary name, without a leading courtesy title (`MR.`, `MS.`, `DR.`, `M/S`) |
| `LAND1` | country (the retired keys `ZR` → `CD` and `YF` → `RS`) |
| `REGISTER_ID` | registration number, `registration_in(country, Company, …)`; placeholders (fewer than four digits, one digit repeated, `123456`) are ignored |
| `ADD_SUPP_INFO` | free text, split at top-level parentheses. Footnote markers (`*257`) are dropped. Notes starting `a.k.a.`, `also`, `also known as`, `f/k/a`, `formerly (known\|operating) as`, `now known as`, `d/b/a`, `(also) doing business as/under` and the like, and unlabelled names (often the name in Chinese, Ukrainian or Khmer) become aliases, without courtesy titles. `Reg. No`, `Registration No`, `CNPJ` → company registration; `TIN`, `Tax ID` → tax registration; `ID` → company registration for organizations only; a bare 18-character unified social credit code → company registration. `NATIONAL ID`, `Physical Address`, `BUT ONLY FOR …` scope notes and `as a successor or assign to …` are dropped |
| `DEBAR_REASON` | for a cross-debarment (`Cross Debarment: ADB`, spelled several ways) the programme `Cross-debarment: <origin bank>` (ADB, AfDB, EBRD, IDB); otherwise the programme `World Bank debarment` and the grounds as written, whitespace collapsed |
| `DEBAR_FROM_DATE` | `since` |

A registration number needs the record's country; without one it is counted in `skipped_identifiers`, as are numbers that fail normalization or look like placeholders. Aliases joined in one note (`d/b/a A, B and C`) stay one alias, since the list's company names contain commas and `and` themselves.

Dropped: street address, city, state and postal codes, country name (`LAND1` is used), name prefixes and suffixes (`SUPP_PRE_ACRN`, `SUPP_POST_ACRN`), `INELIG_FLG` and eligibility status (the grounds carry the same distinction), `INELIGIBLY_STATUS` (`Ongoing`, `Permanent`), the end date, D&B ids, internal SAP and audit fields, and Table 2 ("Other Sanctions", letters of reprimand and conditional non-debarments), which is not in the JSON. There is no page per entry, so `link` stays empty.

On the 2026-11-23 publication (1 530 records, 1.7 MB): 1 530 entries, none ended, none skipped; 859 World Bank debarments and 671 cross-debarments (ADB 357, IDB 145, EBRD 126, AfDB 43); 1 254 organizations, 268 persons, 8 unknown; 433 aliases; 214 registration numbers in 59 schemes (most `cn-reg` 46, `vn-reg` 28, `hk-reg` 23, `tr-reg` 15), 3 numbers skipped; every entry carries `since`. The parse peaks at under 5 MB resident memory.

## Limits

`MAX_ENTRIES` (50 000) entries, 64 KiB per JSON string, `MAX_PER_ENTRY` (64) notes read from one record's additional information, names and registration numbers per entry, JSON nesting depth 128. Exceeding the entry limit returns `TooManyEntries`; a longer string or deeper nesting returns `Malformed`.

## Tests

`fixtures/sanctioned.json` holds invented records in the publisher's format (a firm with a former name and a registration number; a person with a title, an alias and a national id; a cross-debarred firm with a Chinese name, a unified code and a placeholder number; a record whose period has ended; a record without a name; a duplicate id; an unknown-type record with a retired country key and no refresh date; an affiliate with a tax number, a placeholder and a trade name; a record with nothing usable), run through the conformance suite and checked field by field. Unit tests cover the note parser, courtesy titles and placeholders; others cover other documents, invalid UTF-8, overlong strings, trailing data, read and sink errors. `mise run network` downloads the live listing with `curl` and the source's header and prints counts by programme, kind and registration scheme.
