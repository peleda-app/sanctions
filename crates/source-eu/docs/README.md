# sanctions-source-eu

Reads the European Commission's consolidated list of persons, groups and entities subject to EU financial sanctions, in the Financial Sanctions Files (FSF) XML format 1.1, in one streaming pass.

| Constructor | List id | Publication |
| --- | --- | --- |
| `EuSource::new()` | `eu-fsf` | `xmlFullSanctionsList_1_1` from the FSF public files, with the public token in `info().url` |

`sanction`, reuse authorised under Commission Decision 2011/833/EU. Fetching is the caller's job; `info().url` is the download URL.

## Mapping

Nearly every value is an attribute. The file has a default namespace (`http://eu.europa.ec/fpi/fsd/export`); elements are matched by local name.

| FSF | Entry |
| --- | --- |
| `export/@generationDate` | `Publication::published` (its date part) |
| `sanctionEntity/@euReferenceNumber` | entry id (`eu-fsf:EU.27.28`); an entity without it is skipped |
| `sanctionEntity/@designationDate` (`YYYY-MM-DD`) | `since`; absent on about one entity in eleven |
| `subjectType/@code` | `person` → `person`, `enterprise` → `organization`, else `unknown` |
| `nameAlias/@wholeName` | names: the first strong one is primary, later ones aliases, `strong="false"` weak; an empty `wholeName` falls back to `firstName middleName lastName` |
| `regulation/@programme` | programmes, such as `UKR` or `IRN` |
| `citizenship/@countryIso2Code`, `address/@countryIso2Code` | countries; the placeholder `00` (unknown) is dropped |
| `address/contactInfo` with `key="EMAIL"` | email identifiers |
| `address/contactInfo` with `key="WEB"` | domain identifiers, the host of each URL |
| `identification` with `identificationTypeCode="imo"` | IMO identifiers, from `number`, else `latinNumber` |
| `identification` with `identificationTypeCode="swiftbic"` | BIC identifiers |
| `identification` with `identificationTypeCode` `regnumber`, `fiscalcode` or `taxid` | registration identifiers, see below |
| `identification` with `identificationTypeCode="other"` and country `RU` | `ru-ogrn` or `ru-inn` when the number passes their check digits, else nothing |

### Registration and tax numbers

`regnumber` is a register number, `fiscalcode` and `taxid` are tax numbers. The scheme follows `countryIso2Code`, lowercased:

- Russia: a register number of 13 or 15 digits is `ru-ogrn`, a tax number of 10 or 12 digits `ru-inn`; a value of another length that passes the OGRN or INN check digits takes that scheme; the rest is `ru-reg` or `ru-tax`.
- United Kingdom: a register number `Identifier::registration` accepts as a company number is `gb-crn`, else `gb-reg`.
- France: a register number of 9 or 14 digits is `fr-siren`.
- Elsewhere: `cc-reg` for register numbers, `cc-tax` for tax numbers.

A trailing parenthesised remark (`100000001(УНП)`) and a leading label ending in `:` are removed first, and a tax number loses a leading copy of its country code. A number with the country `00` (unknown), of any of these types or `other`, is taken only when the entity has a Russian citizenship or address and the number passes the OGRN or INN check digits; otherwise it is dropped without being counted. Numbers that fail normalization are counted in `skipped_identifiers`.

The list has no public page per entity. Each `regulation` names the act that last amended the entity, not the one that listed it, so it is not used as `link`.

`euReferenceNumber` is the id the Commission shows for an entity on the FSF site and keeps across amendments; `logicalId` is an internal database key and is not used.

Contact values are free text. One value often holds several addresses separated by `;`, `,`, `/`, `-`, `and` or spaces, and single addresses are sometimes broken by stray spaces (`info@ example.org`). The source splits on the separators and joins a piece back to the one before it when that one is not yet complete: an email whose domain has no dot, a URL whose host has no dot or is `www.` plus one label, or a piece that starts or ends with `.`, `@`, `:` or `-`. Labels such as `Website:` and soft hyphens are removed. A website whose host stays incomplete, and any value that fails normalization, is counted in `skipped_identifiers`.

Skipped: identity documents marked `knownFalse="true"`, identifiers that fail normalization (counted in `skipped_identifiers`), entities without an `euReferenceNumber`, without any name or identifier, or repeating an `euReferenceNumber` already seen (counted in `skipped_records`; the first entity with an id is kept).

Dropped: dates and places of birth, addresses beyond their country and contact details, phone and fax numbers, identity documents other than IMO, SWIFT BIC, registration and tax numbers (passports, national ids, `other` numbers outside Russia), remarks, regulation details, gender, function and title.

The `imo` identification type holds both ship IMO numbers and IMO company numbers of shipping and ship management companies. Company numbers use a different check digit, so nearly all of them fail the ship check and are dropped; the few that pass by chance are kept as IMO identifiers of their entity. The list has no vessel subject type: ships appear as `enterprise`.

Website values sometimes point at a page on a shared platform (a social network profile, a messenger channel, a hosted site builder page) or at a subsidiary's page on its parent's site. The source takes the host of every URL, as the OFAC source does, so those entries carry the platform's domain.

On the 2026-11-20 publication: 6 303 entries (4 506 persons, 1 797 organizations), none skipped; 570 email addresses, 624 domains, 9 BIC codes, 5 IMO numbers; 37 identifiers dropped (36 IMO company numbers, one truncated website). The parse peaks at about 3 MB resident memory over the 26 MB file.

On the 2026-11-20 file fetched on 2026-11-23: 5 732 entries with `since`; 1 541 registration numbers: 876 `ru-inn`, 460 `ru-ogrn`, 64 `ru-reg`, 4 `ru-tax`, 2 `gb-crn`, and `ir-reg` 33, `by-reg` 21, `ua-reg` 12, `ua-tax` 12, `ae-reg` 10, `cn-reg` 9 and a few more; no LEI (the format has no type for it). 10 numbers fail normalization: three placeholders `-`, Cyrillic text (`ИНН 7700000000`, `КПП …`, `(ИНН): …`, Kyrgyz numbers ending in `ООО`), a stray Cyrillic letter inside a Chinese credit code and `13/KATANA (N)-005249`. Totals on that file: 65 skipped identifiers, 36 of them IMO company numbers.

## Limits

`MAX_ENTRIES` (100 000) entries, nesting depth 64, 64 KiB per attribute value, 1 000 names, identifiers, countries and programmes per entry. Exceeding the entry limit returns `TooManyEntries`, deep nesting returns `Malformed`; longer values and further items are cut.

## Tests

`fixtures/fsf-1-1.xml` holds invented entities in the publisher's format, including escaped `&amp;` and `&quot;`, empty and namespaced elements, several aliases, a weak alias, an unknown `00` country, broken contact values, a known false document, register, tax and `other` numbers with known and unknown countries, designation dates good and bad, and entities to skip. It runs through the conformance suite and is checked field by field; the contact splitter has its own cases. `mise run network` downloads the live publication with `curl` and checks its counts; `SANCTIONS_EU_FILE=<path> cargo test -p sanctions-source-eu -- --ignored local_copy` reads a saved copy.
