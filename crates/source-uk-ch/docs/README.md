# sanctions-source-uk-ch

Reads the UK Companies House Free Company Data Product, a monthly snapshot of every live company on the register, in one streaming pass and keeps the companies whose status names insolvency proceedings: liquidation, administration, receivership and voluntary arrangements.

| Constructor | List id | Publication |
| --- | --- | --- |
| `CompaniesHouseSource::new()` | `uk-ch-insolvency` | `BasicCompanyDataAsOneFile-YYYY-MM-01.zip` from `download.companieshouse.gov.uk` |

Every entry is an `insolvency` organization. Natural persons are not in the publication. Licence: Open Government Licence v3.0. Companies House states that material it produces, database rights included, is Crown copyright made available under the OGL v3.0, and that it places no restriction on how information on the public register is used ("Public task, copyright and Crown copyright" on GOV.UK). Attribution: "Contains public sector information licensed under the Open Government Licence v3.0. Source: Companies House".

## Publication

One zip archive holding one CSV file, `BasicCompanyDataAsOneFile-YYYY-MM-01.csv`, of every live company (no dissolved ones). The snapshot is compiled to the end of the previous month, named after the first day of the current one and put up within five working days of the month's start; the previous month's archive is then removed (on 2026-11-23 the November file answered and the October one returned 404). The same data is also split into seven `BasicCompanyData-YYYY-MM-01-partN_7.zip` files, which this source does not use. `info().url` is the download page; `urls(today)` gives this month's archive, then last month's, for the first days of a month before the new snapshot is up.

On 2026-11-23: the 2026-11-01 archive is 494 554 856 bytes (472 MiB) deflated, holding a 2 814 210 743 byte (2.6 GiB) CSV of 5 711 779 companies in 55 columns. Text is UTF-8, every field is quoted, records end in `\n`, and several header names start with a space (` CompanyNumber`, ` PreviousName_1.CompanyName`), so headers are matched trimmed.

## Streaming

The archive is read from the caller's reader without seeking: the first local file header is parsed with the `zip` crate's streaming reader, its data is inflated on the fly and the inflated CSV is parsed record by record with the `csv` crate, each record mapped and handed to the sink before the next is read. After the CSV, the rest of the archive (the central directory) is read through and must end with a whole end of central directory record, so an archive cut after its data is not taken as complete; the zip reader checks the entry's CRC-32 at its end. Archives whose first entry uses a data descriptor (no sizes in the local header) are refused as malformed, since a stream cannot find where such an entry ends; the publisher's archive does not use one. Only the first entry is read and it must be a `.csv` file; later entries are skipped. A guard between the inflater and the CSV parser refuses any record longer than 64 KiB, so a hostile archive never makes the parser buffer an unbounded record.

A failure of the caller's reader returns `Read`; a cut, corrupt or foreign archive, invalid UTF-8, a missing `CompanyName`, `CompanyNumber` or `CompanyStatus` column or an overlong record returns `Malformed`, naming a line or byte position, never record content.

## Statuses kept

A company is kept when its `CompanyStatus` contains (case-insensitively) `liquidation`, `administration`, `receiver` or `voluntary arrangement`. On the 2026-11-01 file:

| `CompanyStatus` | Companies | Kept |
| --- | ---: | --- |
| `Active` | 5 179 256 | no |
| `Active - Proposal to Strike off` | 417 325 | no |
| `Liquidation` | 107 871 | yes |
| `In Administration` | 3 707 | yes |
| `Live but Receiver Manager on at least one charge` | 2 169 | yes |
| `Voluntary Arrangement` | 583 | yes |
| `In Administration/Administrative Receiver` | 396 | yes |
| `RECEIVERSHIP` | 182 | yes |
| `ADMINISTRATION ORDER` | 121 | yes |
| `ADMINISTRATIVE RECEIVER` | 105 | yes |
| `In Administration/Receiver Manager` | 52 | yes |
| `RECEIVER MANAGER / ADMINISTRATIVE RECEIVER` | 10 | yes |
| `VOLUNTARY ARRANGEMENT / ADMINISTRATIVE RECEIVER` | 1 | yes |
| `VOLUNTARY ARRANGEMENT / RECEIVER MANAGER` | 1 | yes |

That is 115 198 entries, no record or identifier skipped. `Live but Receiver Manager on at least one charge` is kept: a receiver has been appointed over part of the company's assets, which is receivership even while the company trades. The file holds no `Dissolved` or other status; any status without one of the four words is not taken and not counted.

## Mapping

| Free Company Data Product | Entry |
| --- | --- |
| archive entry name `…-YYYY-MM-DD.csv` | `Publication::published`; `None` if the name carries no date |
| `CompanyNumber` | entry id (`uk-ch-insolvency:` and the number normalized by `Identifier::registration("gb-crn", …)`: upper case, digit-only numbers padded to 8) and the identifier `registration:gb-crn:<number>`. A number that is not 8 letters and digits after normalization, or repeats one already seen, skips the record |
| `CompanyName` | primary name |
| `PreviousName_1.CompanyName` … `PreviousName_10.CompanyName` | aliases, in that order |
| `RegAddress.Country`, `CountryOfOrigin` | countries: `ENGLAND`, `WALES`, `SCOTLAND`, `NORTHERN IRELAND`, `UNITED KINGDOM`, `Great Britain` → `GB`, and plainly spelled-out countries (`UNITED STATES`, `IRELAND`, `ISLE OF MAN`, `GUERNSEY`, `JERSEY`, `GERMANY`, `VIRGIN ISLANDS, BRITISH` and a few others); groupings (`CHANNEL ISLANDS`, `VIRGIN ISLANDS`), postcodes and county names written in the country field, and empty values are dropped |
| `CompanyStatus` | the one programme, as written |
| — | `link`: `https://find-and-update.company-information.service.gov.uk/company/<number>` |
| — | `since`: `None`; the file carries no date of the proceedings |

The `URI` column (`http://business.data.gov.uk/id/company/<number>`) is not used for `link`: those URIs answered 403 on 2026-11-23, while the Find and update company information page is the publisher's live page for the company.

Dropped: registered office street address, post town, county and postcode, care-of and PO box, company category, dissolution and incorporation dates, accounts, returns and confirmation statement dates, mortgage counts, SIC codes, limited partnership counts, the `URI` column and the dates of previous names.

On the 2026-11-01 file 115 108 entries carry a country (all but 90 of them `GB`), 21 181 aliases come from previous names, and the live parse (release build, download piped in with `curl`) took 12 s and peaked at 18 MB resident memory, the download included.

## Limits

`MAX_ENTRIES` (500 000) entries, `MAX_RECORD` (64 KiB) per CSV record, 100 previous-name columns. Exceeding the entry limit returns `TooManyEntries`; a longer record returns `Malformed`. Memory is one record, the inflater's window and buffers, and the set of company numbers already given out (one short string per entry).

## Tests

`fixtures/BasicCompanyDataAsOneFile-2026-03-01.csv` holds invented companies in the publisher's CSV format (its exact header with the leading spaces, every field quoted): one in liquidation with two previous names, one in administration with an `SC` number, an active company and one with a proposal to strike off (not taken), a receiver manager on a charge with an `NI` number, an overseas company in a combined status with a foreign country of origin, a number too long to be valid, a repeated number, a short number that is padded and a name with a comma and quotes, a dissolved company (not taken) and a nameless partnership kept on its number. The tests build the zip archive from it at run time with the `zip` crate's writer, so no binary file is committed, then run the conformance suite and check the entries field by field. Other tests cover a non-CSV first entry, an empty archive, a foreign header, invalid UTF-8, an overlong record, corrupt deflate data, read failures at several points, and `urls`. `mise run network` finds the current archive from `urls`, downloads it with `curl` and prints counts by status and country.
