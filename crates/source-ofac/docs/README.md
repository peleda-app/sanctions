# sanctions-source-ofac

Reads OFAC's advanced XML from the Sanctions List Service in one pass.

| Constructor | List id | Publication |
| --- | --- | --- |
| `OfacSource::sdn()` | `us-ofac-sdn` | `SDN_ADVANCED.XML`: Specially Designated Nationals and Blocked Persons |
| `OfacSource::consolidated()` | `us-ofac-cons` | `CONS_ADVANCED.XML`: the non-SDN lists (Sectoral Sanctions Identifications and others) |

Both are `sanction`, public domain. Fetching is the caller's job; `info().url` is the download URL.

## Mapping

| OFAC | Entry |
| --- | --- |
| `DateOfIssue` | `Publication::published` |
| `DistinctParty/@FixedRef` | entry id (`us-ofac-sdn:<FixedRef>`); a party without it is skipped |
| `Profile/@PartySubTypeID` through `PartySubTypeValues` and `PartyTypeValues` | `vessel` and `aircraft` by subtype, then `Individual` → `person`, `Entity` → `organization`, else `unknown` |
| `Alias` in identities not marked `False="true"` | names: `Primary="true"` → primary, `LowQuality="true"` → weak, else alias; name parts ordered first, middle, patronymic, matronymic, last, maiden, nickname, then others |
| features `Email Address`, `Website`, `SWIFT/BIC`, `Digital Currency Address - *` | identifiers; email, website and currency values are split on whitespace, `;` and `,` |
| feature `Location` → `Locations` → `CountryValues/@ISO2` | countries |
| `IDRegDocuments` of type `Vessel Registration Identification` | IMO identifiers of the party owning the identity |
| `IDRegDocuments` of type `Legal Entity Number` | LEI identifiers (checksum checked by `Identifier::lei`), whatever the issuing country |
| `IDRegDocuments` of a company register type, with `IssuedBy-CountryID` | registration identifiers, see below |
| `IDRegDocuments` of a tax number type, with `IssuedBy-CountryID` | registration identifiers, see below |
| `SanctionsEntries/SanctionsEntry/EntryEvent/Date` (by `ProfileID`) | `since`: the earliest event date of the party's sanctions entries |
| `DistinctParty/@FixedRef` | `link`: `https://sanctionssearch.ofac.treas.gov/Details.aspx?id=<FixedRef>`, the party's page in OFAC's Sanctions List Search |

### Registration and tax numbers

Company register types: `Registration Number`, `Registration ID`, `Business Registration Number`, `Business Registration Document #`, `Company Number`, `UK Company Number`, `Commercial Registry Number`, `C.R. No.`, `Romanian C.R.`, `Certificate of Incorporation Number`, `Government Gazette Number`, `Public Registration Number`, `Chamber of Commerce Number`, `Istanbul Chamber of Comm. No.`, `Dubai Chamber of Commerce Membership No.`, `Registration Certificate Number (Dubai)`, `Folio Mercantil No.`, `Matricula Mercantil No`, `Trade License No.`, `Economic Register Number (CBLS)`, `Unified Social Credit Code (USCC)`, `United Social Credit Code Certificate (USCCC)`, `Central Registration System Number`, `Enterprise Number`, `Business Number`, `Entity Code`, `Organization Code`, `C.I.N.` and the OGRNIP type. Tax number types: `Tax ID No.`, `V.A.T. Number`, `NIT #`, `RUC #`, `RIF #`, `R.F.C.`, `RFC`, `C.U.I.T.`, `N.I.F.`, `C.I.F.`, `Fiscal Code`, `Italian Fiscal Code`, `Romanian Tax Registration`, `Paraguayan tax identification number`, the NUIT type, `RTN` and `US FEIN`. They are taken for every kind of party, persons included.

The scheme follows the issuing country (`cc`, lowercase ISO 3166-1):

- Russia: a register number of 13 or 15 digits is `ru-ogrn`, a tax number of 10 or 12 digits `ru-inn`; a value of another length that passes the OGRN or INN check digits (an OGRN filed as a tax number, say) takes that scheme; the rest is `ru-reg` or `ru-tax`. `Government Gazette Number` (the OKPO code) lands in `ru-reg`.
- United Kingdom: a register number `Identifier::registration` accepts as a company number is `gb-crn`, else `gb-reg`.
- France: a register number of 9 or 14 digits (SIREN or SIRET) is `fr-siren`.
- Elsewhere: `cc-reg` for register numbers, `cc-tax` for tax numbers.

Before normalization a trailing parenthesised remark (`(Russia)`) and a leading label ending in `:` (`CUD:`) are removed, and a tax number loses a leading copy of its country code (`BG 121024920` → `bg-tax:121024920`). A number without an issuing country is taken only when the party has a Russian location and the number passes the OGRN or INN check digits; other numbers without a country are dropped without being counted. Personal documents (passports, national ids, driving licences, `C.U.R.P.`, `Cedula No.` and the like), `License`, `Registered Charity No.`, `Branch Unit Number`, `MSB Registration Number`, `Global Intermediary Identification Number`, `Chinese Commercial Code` and other types are not taken.

### Designation dates and holding entries

`SanctionsEntries` come after the parties, so the parse holds every finished entry (bounded by `MAX_ENTRIES`) until `</Sanctions>` and then hands them to the sink in file order. Only event dates with a valid month and day are taken.

Reference values are matched by their text, not by numeric id, so renumbering by OFAC does not break the mapping.

Skipped: feature versions with reliability `False`, documents with validity `Fraudulent`, identifiers that fail normalization (counted in `skipped_identifiers`), parties with no name and no identifier or repeating a `FixedRef` already seen (counted in `skipped_records`; the first party with an id is kept).

Dropped for now: sanctions programmes, nationality and citizenship, dates of birth, addresses beyond the country, personal identity documents, relationships between parties.

On the 2026-11-23 SDN publication: 19 629 entries, 370 email addresses, 1 315 domains, 1 068 currency addresses, 227 BIC codes, 1 501 IMO numbers, 177 LEIs and 13 210 registration numbers (3 764 `ru-inn`, 3 230 `ru-ogrn`, 305 `ru-reg`, 23 `ru-tax`, 91 `gb-crn`, 2 `fr-siren`, the rest `cc-reg` and `cc-tax` in 140 countries; most numerous `hk-reg` 734, `ae-reg` 618, `ir-reg` 395, `mx-tax` 370, `cn-reg` 352, `mx-reg` 335, `tr-reg` 301); every entry has `since` and `link`. 33 identifiers fail normalization: 9 values filed as LEIs that are not (VAT numbers, truncated or mistyped codes), 6 registration numbers with characters outside letters and digits (`3048*1`, `12/YAKANA(N)006981`, a value with two numbers), and published IMO numbers failing the check digit. About 240 registration and tax numbers carry no issuing country and are dropped. The consolidated publication of 2026-11-04: 486 entries, 15 LEIs, 216 `ru-inn`, 238 `ru-ogrn` (most of them without an issuing country, recovered by check digit), 51 `ru-reg`. The parse peaks at about 22 MB resident memory over the 128 MB SDN file, most of it the held entries.

## Limits

`MAX_ENTRIES` (200 000) entries, nesting depth 64, 64 KiB of text per element, 1 000 names, identifiers, countries and name part groups per entry, a million rows per lookup table. Exceeding the entry limit returns `TooManyEntries`; the others return `Malformed` or cut the value.

## Tests

`fixtures/sdn-advanced.xml` holds invented parties in the publisher's format (LEIs with good and bad check digits, register and tax numbers from several countries, numbers without a country, a fraudulent document, several sanctions entries per party), run through the conformance suite and checked field by field. `mise run network` downloads both live publications with `curl` and checks their counts.
