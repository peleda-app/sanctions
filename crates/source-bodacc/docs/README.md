# sanctions-source-bodacc

Reads collective proceedings (procédures collectives) of French companies from the BODACC open data published by DILA, and lists the legal entities whose latest judgment leaves them in proceedings or freshly liquidated. Personal insolvency of natural persons is never collected.

| Constructor | List id | Publication |
| --- | --- | --- |
| `BodaccSource::new()` | `fr-bodacc` | JSON export of the `annonces-commerciales` dataset on `bodacc-datadila.opendatasoft.com`, family `collective`, notices of the last 18 months |
| `BodaccSource::with_window(months)` | `fr-bodacc` | the same with another window (at least one month) |

`insolvency`, under the Licence Ouverte 2.0 (Etalab), which DILA's BODACC and BODACC API presentations name; data.gouv.fr lists the dataset under the Licence Ouverte. Fetching is the caller's job.

## Download

`urls(today)` gives one export URL (Explore API v2.1) with an absolute date window, so every download on the same day asks for the same notices:

```text
https://bodacc-datadila.opendatasoft.com/api/explore/v2.1/catalog/datasets/annonces-commerciales/exports/json
  ?select=id,dateparution,typeavis,listepersonnes,jugement,parutionavisprecedent
  &where=familleavis='collective' and dateparution>=date'<today minus 18 months>'
  &order_by=dateparution,id
```

(percent-encoded). `info().url` is the same export with the ODSQL window `dateparution>=now(months=-18)`, relative to the server's clock; `urls` falls back to it when `today` is not a `YYYY-MM-DD` date. The window start keeps the day of the month, clamped to the end of a shorter month.

On 2026-11-23 the 18-month export held 305 127 notices: 375 MB of JSON, 52 MB with `Accept-Encoding: gzip` (the server compresses on request and sends no length), in about 35 seconds. The `jugement` text (`complementJugement`) and the addresses in `listepersonnes` make up most of it; ODSQL cannot select inside these JSON strings, and a server-side filter on `typePersonne` would only save 14 % while depending on how the strings are spaced, so the source filters itself.

## Streaming and memory

The top-level array is walked with a `serde_json` visitor, one notice at a time; its two JSON-in-a-string fields (`listepersonnes`, `jugement`) and `parutionavisprecedent` are decoded from that one notice. A guard checks UTF-8 and caps every JSON string at 64 KiB before the parser sees it. Each notice is folded into a map keyed by SIREN that keeps, per company, the latest name, the latest decisive judgment, the latest ongoing step and the latest opening judgment; judgment natures are interned. Entries are handed to the sink only after the whole array has been read and closed, in SIREN order, so a truncated export gives no entries at all. The result does not depend on the order of notices in the file.

On the 2026-11-23 export the parse peaks at 58 MB resident memory (release build, the test harness included) for 175 184 companies.

## Rules

Per notice:

- **Natural persons are skipped.** Every person in `listepersonnes.personne` (one object or a list) carries `typePersonne`: `pm` (personne morale) is a legal entity and is kept, `pp` (personne physique) is a natural person, individual entrepreneurs and EIRL included, and is skipped; persons with any other type are ignored. A notice naming several persons applies to each legal entity in it.
- **The SIREN** is `numeroImmatriculation.numeroIdentification` (RCS) or, for craft companies registered only at the Répertoire des métiers, `inscriptionRM.numeroIdentificationRM`, spaces removed: 9 digits, or the first 9 of a 14-digit SIRET. Legal entities without one (unregistered associations, `nonInscrit`) are skipped and the notice counts in `skipped_records`, as does a notice without an id, a valid `dateparution`, a decodable `jugement` with a `nature`, or a decodable `listepersonnes`.
- **Corrections.** A `rectificatif` replaces the notice its `parutionavisprecedent` names; an `annulation` (or a `jugement.type` of `annule`) cancels it and counts for nothing itself. The referenced notice id is the bulletin letter, `numeroParution` and `numeroAnnonce` (`A` + `20260065` + `2111`). Cancelled ids are collected up to 100 000 and removed from every company at the end. A company only keeps the latest notice of each kind, so when that one is cancelled the company falls back to its latest notice of the other kind, or is dropped, rather than to an earlier notice of the same kind.

Each judgment `nature` is classed (with `famille` as context, matching case-insensitively and with either apostrophe):

| Class | Natures | Effect |
| --- | --- | --- |
| opening | famille `Jugement d'ouverture`: opening of sauvegarde, accelerated sauvegarde, redressement or liquidation judiciaire, extension of a proceeding, appointment of the proceeding's officers | decisive, kept; its judgment date is `since` |
| open | famille `Jugement prononçant` (conversions, résolution du plan with a new proceeding), `Loi de 1967` liquidation des biens, résolution du plan, reprise de la procédure de liquidation, plan de cession, mettant fin … et ouvrant une procédure | decisive, kept |
| plan | adoption or change of a continuation plan (plan de redressement, de sauvegarde, de continuation, de traitement de sortie de crise) | decisive, dropped: the company trades again under the plan; a failed plan comes back as a résolution |
| closed | clôture pour extinction du passif, clôture de la procédure de sauvegarde, mettant fin à la procédure, clôture à défaut d'arrêté du plan, rétractation sur tierce opposition | decisive, dropped |
| gone | clôture pour insuffisance d'actif (any wording), other closing judgments | decisive, kept for 183 days (`CLOSED_KEEP_DAYS`) after the judgment date, counted back from the publication date, then dropped: the company is liquidated and struck off, but mail in its name in the following months is worth a tag |
| ongoing | famille `Avis de dépôt` (claims lists, distribution plans), other judgments and orders, appeal court rulings, change of the date of cessation of payments, change of a plan de cession | kept only if the company has no decisive judgment in the window: proof of a proceeding opened before it |
| ignored | faillite personnelle, interdiction de gérer | about a director, not the company's proceeding; no effect |

A company's state is its latest decisive judgment, ordered by judgment date (or `dateparution` without one), then `dateparution`, then notice id; failing that, its latest ongoing step. Appeal rulings that overturn a decision (`infirmant`) are ongoing, since the notice does not say which decision.

## Mapping

| BODACC | Entry |
| --- | --- |
| latest `dateparution` of any notice | `Publication::published` |
| SIREN | entry id (`fr-bodacc:` and the 9 digits), identifier `registration` `fr-siren:<SIREN>` |
| `denomination` of the company's latest notice | primary name |
| `sigle` of that notice | alias |
| | kind `organization`, country `FR` |
| `jugement.nature` of the judgment that sets the state, as written | the one programme, such as `Jugement d'ouverture de liquidation judiciaire` |
| `jugement.date` of the latest opening judgment, if it is not after the state's judgment | `since`; absent when the opening is older than the window |
| `id` of the notice that sets the state | `link`: `https://www.bodacc.fr/pages/annonces-commerciales-detail/?q.id=id:<id>` |

Dropped: `complementJugement`, `activite`, `formeJuridique`, addresses and `ville`/`cp`, `nomGreffeImmat`, court (`tribunal`), department and region, establishments, and the names of natural persons. Dataset fields outside the `select` (`commercant`, `registre`, `url_complete`, bulletin and PDF details, other families' fields) are not downloaded; `registre` repeats the numbers in `listepersonnes`, and `url_complete` is the link built from the id. The `listepersonnes` objects carry no trade name (`nomCommercial`), so the only alias is the `sigle`.

## Live counts

The 2026-11-23 export (notices published 2025-05-23 to 2026-11-22): 305 127 notices, 44 137 natural persons skipped, 4 399 legal entities without a SIREN, 1 780 corrections and cancellations, 175 184 companies. **116 696 entries**: 74 282 with an opening or open judgment, 21 461 known only from an ongoing step, 20 953 closed for insufficient assets in the last 183 days. Dropped: 47 729 closed for insufficient assets earlier, 7 610 under a continuation plan, 1 177 closed favourably, 1 926 with only personal-sanction notices, 46 whose notices were all cancelled. 75 439 entries carry `since`, 6 073 an alias; no identifier was refused; 4 383 notices counted in `skipped_records`. Largest programmes: opening of liquidation judiciaire 41 846, insufficient-assets closure 20 935, conversion into liquidation 14 533, opening of redressement judiciaire 10 504, claims list filed 9 056, other judgment or order 8 171.

## Limits

`MAX_COMPANIES` (500 000) companies per export, which also caps entries (`TooManyEntries`); 100 persons per notice (extra ones are read and dropped); 4 096 distinct judgment natures (`Malformed` beyond); 100 000 cancelled notice ids (further ones are not recorded); 64 KiB per JSON string (`Malformed`); JSON nesting depth 128.

## Tests

`fixtures/collective.json` holds invented notices in the export's format: a liquidation with a later claims list and a sigle, a redressement converted into liquidation, a redressement closed for extinction of debts, liquidations closed for insufficient assets recently and long ago, a sauvegarde ending in a plan, a natural person, an unregistered association, a craft company known only from a claims list, an extension naming a company and a natural person, a cancelled opening, a corrected opening with a new name, a personal bankruptcy, and a notice with an undecodable judgment. They run through the conformance suite and are checked field by field, by rule counts and in reverse order. Other tests cover the judgment classes, dates and windows, the URLs, non-export documents, invalid UTF-8, overlong strings, empty exports and read errors. `mise run network` downloads the live export with `curl --compressed` and prints counts by rule and programme.
