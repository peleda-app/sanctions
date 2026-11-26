# sanctions-source-uk

Reads the UK Sanctions List XML published by the Foreign, Commonwealth and Development Office in one streaming pass. Since OFSI's consolidated list closed in January 2026 this is the single UK list.

| Constructor | List id | Publication |
| --- | --- | --- |
| `UkSource::new()` | `uk-fcdo` | `UK-Sanctions-List.xml` from `sanctionslist.fcdo.gov.uk` |

`sanction`, Open Government Licence v3.0. Fetching is the caller's job; `info().url` is the download URL.

## Mapping

| UK list | Entry |
| --- | --- |
| `DateGenerated` (`DD/MM/YYYY`) | `Publication::published` |
| `Designation/DateDesignated` (`DD/MM/YYYY`) | `since` |
| `Designation/UniqueID` | entry id (`uk-fcdo:RUS0001`); a designation without a valid id, or repeating one already seen, is skipped |
| `IndividualEntityShip` | `Individual` → `person`, `Entity` → `organization`, `Ship` → `vessel`, else `unknown` |
| `Names/Name`: `Name1` … `Name5` then `Name6`, joined with spaces | names: `Primary Name` → primary; `Primary Name Variation` → alias; `Alias` → weak when `AliasStrength` is `Low quality a.k.a`, else alias. Name types are matched without regard to case |
| `NonLatinNames/NonLatinName/NameNonLatinScript` | alias names |
| `EmailAddresses/EmailAddress`, `Websites/Website` | email and domain identifiers, see below |
| `ShipDetails/Ship/IMONumbers/IMONumber` | IMO identifiers (`IMO9876543`) |
| `Nationality`, `AddressCountry`, `CurrentBelievedFlagOfShip` | countries, through a built-in table of the UK Government's country names |
| `RegimeName` | programmes, as written (`The Russia (Sanctions) (EU Exit) Regulations 2019`) |
| `EntityDetails/Entity/BusinessRegistrationNumbers/BusinessRegistrationNumber` | LEI and registration identifiers, see below |

### Email and website fields

The publisher types these by hand, so one field may hold several values, words, or a value in the wrong field. Each field is split on `,`, `;`, `|` and whitespace (including no-break spaces); surrounding brackets and quotes are trimmed; words without `.` or `@` (`and`, `Social media:`, `Unknown`) are ignored. A value with `@` and no `/` becomes an email address, anything else a domain, whichever of the two fields it was in.

A value broken by a stray space (`info@example example.org`, `www.example example.org`) fails as a whole: the failing head is counted once in `skipped_identifiers` and the dotted fragment after it is dropped with it, so a fragment such as `example.org` never becomes a domain that the publisher did not list. `www.` followed by a single label is treated as such a broken head.

Websites on shared platforms (`vk.com`, `t.me`, `instagram.com`, `youtube.com`, `web.archive.org`, `sites.google.com` and a few more) are dropped and counted: a profile page names the platform, and a domain identifier would match all of its mail.

### Business registration numbers

The field is free text (`OGRN: 1020000000008 INN: 7700000009 KPP: 770001001`, `UK Company no. 123456`, a bare number). It is cut into runs of letters and digits; a run holding a digit is a value and the words since the previous value are its label.

- A 20-character value with valid LEI check digits is an LEI, whatever its label.
- `OGRN` gives `ru-ogrn`.
- `INN` gives `ru-inn` when the entry is linked to Russia (a Russian nationality or address, or a `Russia` word in the label) and the label names no other country (`Kyrgyzstan`, `Belarus`, `УНН`, `BIN`, `VAT` and a few more).
- A generic tax label (`TIN`, `Tax`) gives `ru-inn` for 10 or 12 digits under the same condition.
- `UK company`, `Companies House` or `Company House`, or `CRN` or `Company number` on an entry with a British country, give `gb-crn`.
- `USCC` or `Unified Social Credit Code` give `cn-reg`.
- A value with no label, or only the words `registration`, `number`, `no`, `state`, `business` and `Russia`, on an entry linked to Russia, is `ru-ogrn` or `ru-inn` when it passes their check digits.

Values under an `OGRN`, `INN`, company number or credit code label that fail normalization are counted in `skipped_identifiers`; everything else is ignored without being counted: KPP, OKPO and BIK codes, other countries' numbers, commercial database ids.

The list has no stable public page per designation, so `link` stays empty.

### Countries

The file names countries in words. A fixed table maps the UK Government's spellings (and a few variants such as `DPRK`, `Russian Federation`, `Palestinian`) to ISO 3166-1 alpha-2; Kosovo becomes `XK`. Historic or disputed names (`Former USSR`, `Occupied Golan Heights`) and unknown spellings are dropped silently; they are not identifiers and are not counted.

Dropped: country of birth, addresses beyond the country, phone numbers, dates of birth, passports and national identifiers, positions and titles, business registration numbers other than the ones above, parent companies and subsidiaries, ship type, tonnage, owners and previous flags, sanctions imposed, statements of reasons, OFSI group ids and UN reference numbers.

On the 2026-11-20 publication: 6 448 entries (4 070 persons, 1 685 organizations, 693 vessels), 753 email addresses, 892 domains, 692 IMO numbers; no record skipped; 25 identifiers dropped (17 shared-platform pages, 7 values broken by a stray space, one host without a top-level domain). 5 417 entries carry a country. On the 2026-11-23 publication (6 453 entries, every one with `since`), the 762 business registration fields of 618 entities give 6 LEIs, 286 `ru-inn`, 198 `ru-ogrn`, 22 `cn-reg` and 5 `gb-crn` on 341 entries; 5 labelled values fail (an OGRN written in groups of digits, four 9-digit `INN` values, Uzbek or Belarusian numbers on entries that also carry a Russian address). The parse peaks at about 4 MB resident memory over the 22 MB file.

## Limits

`MAX_ENTRIES` (100 000) entries, nesting depth 64, 64 KiB of text per element, 1 000 names, raw email, website and IMO values, identifiers, countries and programmes per entry. Exceeding the entry limit returns `TooManyEntries`; the others return `Malformed` or cut the value.

## Tests

`fixtures/uk-sanctions-list.xml` holds invented designations in the publisher's format (escaped `&amp;`, multi-value and broken contact fields, a shared-platform page, an invalid IMO number, free-text business registration numbers, an invalid designation date, a designation without an id and one without names), run through the conformance suite and checked field by field. `mise run network` downloads the live publication with `curl` and checks its counts.
