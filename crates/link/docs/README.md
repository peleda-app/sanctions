# sanctions-link

Links list entries to identifiers their publishers do not give, from two open registers. No I/O: the binary downloads the files and runs the queries.

| Register | File or query | Licence | What it adds |
| --- | --- | --- | --- |
| GLEIF BIC-to-LEI relationships | `GLEIF_BIC_LEI_URL`, a zip holding one `LEI,BIC` CSV (about 39 000 rows) | CC0 | the LEI of an entry's BIC, the BICs of an entry's LEI; taken as published |
| Wikidata | `WIKIDATA_QUERY` against `WIKIDATA_SPARQL_URL` as CSV: items with an official website (P856) and an LEI (P1278), UK company number (P2622), SIREN (P1616) or BIC (P2627), about 46 000 rows, 25 s | CC0 | the item's websites (at most 4) and its other identifiers |

## Guarantees

- Only organizations and entries of unknown kind are linked; people, vessels and aircraft never are.
- A Wikidata item is used only when one of its labels or aliases (English, French, German, Russian; `labels_query`, 300 items per query) names the same company as one of the entry's names: `sanctions_names::containment` of at least `MIN_NAME_MATCH` (0.88), which ignores legal forms and lets "Example Bank" cover "Joint Stock Company Example Bank of Somewhere". Wikidata carries mistakes, such as a bank's BIC on an unrelated company; the check drops those.
- Lookup keys are the entry's LEIs, registration numbers and BICs (with their head office), plus what GLEIF linked, so GLEIF's LEI for a listed bank's BIC can find the bank's website on Wikidata.
- Websites on shared hosts are refused by `Identifier::domain`, as everywhere.
- Links are written to `Entry::linked` with their origin (`gleif`, `wikidata:Q…`), replacing earlier links, so the result depends only on the registers given. They never hold mail: the policy treats them like names.
- Every reader caps rows (`MAX_ROWS`) and line length.

## API

`Gleif::parse`, `Wikidata::parse`, `Wikidata::candidates` (item ids to fetch labels for), `labels_query`, `Labels::parse`, `link(entries, gleif, wikidata) -> LinkStats`.
