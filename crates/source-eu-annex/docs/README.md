# sanctions-source-eu-annex

Reads Annex IV of Council Regulation (EU) No 833/2014 from the consolidated text on EUR-Lex. The annex lists natural and legal persons, entities and bodies that are military end users, form part of Russia's military and industrial complex or support its defence and security sector, including suppliers in third countries. Exporting dual-use goods and advanced technology to them is restricted (Articles 2(7), 2a(7) and 2b(1)), so the list is export control rather than financial sanctions.

| Constructor | List id | Publication |
| --- | --- | --- |
| `AnnexIvSource::new()` | `eu-833-annex-iv` | consolidated text of 32014R0833, HTML, from `https://eur-lex.europa.eu/eli/reg/2014/833/eng` |

The ELI without a version date resolves to the latest consolidated version (on 2026-11-23: `02014R0833-20260724`), so `info().url` never changes and `urls()` keeps its default. Consolidation lags the Official Journal by days to weeks: an amendment published but not yet consolidated is missing until EUR-Lex consolidates it. The consolidated text is a documentation tool without legal effect; the Official Journal is authentic.

Licence: EUR-Lex licenses consolidated texts under CC BY 4.0 (© European Union, 1998-2026; the Commission's reuse policy is Commission Decision 2011/833/EU). Reuse requires acknowledging the source and indicating changes: the entries are extracted from the annex table and normalized.

Fetching is the caller's job. EUR-Lex sits behind AWS WAF, which occasionally answers `202` with an empty body (a challenge) instead of the page; `curl -f` treats that as success. Such a body has no Annex IV and the parse fails with `Malformed`, so the caller retries later instead of publishing an empty list.

Entries also on the EU financial sanctions list (`eu-fsf`) stay here: Annex IV restricts exports, the financial list freezes assets, and the legal effect differs.

## Streaming

The page (about 10 MB) is not well-formed XML (unclosed `meta` tags, scripts), so a small tokenizer reads it one byte at a time: tags, text, character references, comments, and raw `script` and `style` content. Before the `ANNEX IV` heading (`<p class="title-annex-1">`) only the `eli:date_document` meta tag is read. Inside the annex, each row of the first-level table is collected as cells of paragraphs and turned into an entry as soon as it ends; the next annex heading closes the annex. The rest of the page is read to check that it ends with `</html>`. EUR-Lex consolidation markers (`►M43`, `►C15`, `▼B`, `◄`) are removed from the text.

## Mapping

| Annex IV | Entry |
| --- | --- |
| `meta property="eli:date_document"` | `Publication::published`, `YYYY-MM-DD` |
| Number (`972.`) | entry id (`eu-833-annex-iv:972`); a non-numeric number is skipped, a repeated one is skipped |
| Name, first paragraph | primary name |
| `Local name:`, `A.k.a:` (and `a.k.a.`, `Aka`, `Alias`, `Local names`, `Chinese company name`), also inside the first paragraph | aliases, split on `;` |
| other name paragraphs | aliases, after any short `Label:` |
| `Name (Abbreviation)` | the name without the brackets plus the bracketed text as an alias when it has two words or six characters (`(АО «Пример»)` kept, `(AARZ)` dropped) |
| `Address(es):`, `Address:`, `Place of registration:`, and unlabelled paragraphs | countries: Hong Kong and Macao when mentioned, else the country name ending last in each `;`-separated address (about 100 names in English), else Moscow, St. Petersburg, Shenzhen, Beijing, Shanghai or New Delhi. Crimea and Sevastopol addresses give no country |
| `Website:` | domains, one per value split on spaces, `;` and `,`; a URL with a path deeper than one short segment (`rostec.ru/about/company/341`, a parent company's page) is dropped and counted in `skipped_identifiers`, as are shared platforms |
| `Email:` | emails; invalid values are counted in `skipped_identifiers` |
| `Registration number:` | registrations, one per `;` (or `), `) separated value: the number without its bracketed or `Label:` label and leading words; the country of the first address, else a hint in the label (`INN`, `OGRN` → RU, `USCC`, `China` → CN, `Hong Kong` → HK, `United Arab Emirates` → AE), else Russian check digits; labels naming tax, INN, TIN, TRN, GST, PAN or VAT give the tax register. Russian numbers become `ru-inn` and `ru-ogrn`, others `<cc>-reg` or `<cc>-tax` |
| Date of listing (`12.9.2014`) | `since` |
| — | `link`: `https://eur-lex.europa.eu/eli/reg/2014/833/eng#anx_IV`; programme `Regulation (EU) No 833/2014, Annex IV`; category `export_control`; kind `unknown` |

The annex has no column saying whether a row is a person or a company (a few rows are persons), so every entry is `unknown`. Dropped: telephone numbers, street addresses, and the amendment references.

On the 2026-11-23 page (consolidated version of 2026-07-24, 10.6 MB): 972 entries, none skipped; 4 268 names; 969 entries with a country (RU 767, HK 65, CN 61, TR 29, AE 12, IN 10, IR 9, KZ 6 and ten more); all 972 with `since`; 855 domains, 850 emails, 954 registrations (716 `ru-inn`); 52 identifiers dropped, mostly deep links into parent-company websites. The parse peaks at about 5 MB resident memory.

## Limits

`MAX_ENTRIES` (10 000) entries and `MIN_ENTRIES` (100): fewer entries mean the page or its markup changed, and the parse returns `Malformed` rather than a truncated list (`with_minimum` lowers it for fixtures and partial copies). 8 KiB per paragraph (longer text is cut), 256 paragraphs per cell, 16 cells per row, 4 KiB per tag (the rest is skipped), 16 nested tables, 1 000 names, identifiers and countries per entry. A page without the `ANNEX IV` heading, with it twice, without numbered rows or cut short before `</html>` is `Malformed`; text that is not UTF-8 is `Malformed`. Errors never carry page content.

## Tests

`fixtures/consolidated.html` is an invented EUR-Lex page: head meta tags, a script and a comment holding `ANNEX IV` decoys, Annex III, Annex IV with a header row, rows with local names, aliases and bracketed abbreviations, a name and local name in one paragraph, a corrigendum marker around a date, an amendment row, a person with an unlabelled Moscow address, a row with nothing usable, a repeated number, character references, comma-joined registrations, a registration placed by its label alone, and a numbered table in Annex V that is not read. It runs through the conformance suite and is checked field by field. Other tests cover pages without the annex, with it twice, without rows, below the minimum, invalid UTF-8, read and sink errors, and the tokenizer, label, bracket, registration, date and country helpers. `mise run network` downloads the live page with `curl` and prints counts by identifier kind and country.
