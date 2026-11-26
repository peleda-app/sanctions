# sanctions-server

The web pages of the open database and the HTTP API, see the route tables in `src/lib.rs`.

| Page | Purpose |
| --- | --- |
| `GET /` | search box and entries per category |
| `GET /search?q=…&category=…&kind=…&list=…&country=…&offset=…` | results, with filters and paging |
| `GET /entry/{id}` | every field of one entry, linked identifiers with their source, the list's provenance |
| `GET /lists` | lists, publishers, dates, licences |
| `GET /api` | the API and downloads |

Pages are rendered on the server with no scripts; every value is HTML-escaped, and pages carry `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'`, `nosniff` and `no-referrer`.

| Route | Purpose |
| --- | --- |
| `POST /v1/check?direction=in\|out&from=…&rcpt=…` | screen a raw message; `401` without the configured bearer token, `400` on bad queries, `413` over the size limit (25 MiB default), `503` when the index fails |
| `GET /v1/range/{prefix}` | one bucket, padded to 4 KiB blocks, `Cache-Control: public, max-age=3600` |
| `GET /v1/snapshot` | the sealed snapshot, from memory or streamed from an immutable file (`Sealed::File`), `503` when that file is gone |
| `GET /v1/delta/{from}` | the sealed delta from an older snapshot to the current one |
| `GET /v1/lists` | snapshot id and list metadata |
| `GET /v1/search?q=…` | search as JSON: `total`, `results` (entry and what matched), `identifier` (the kind the text was read as) |
| `GET /v1/entries/{id}` | one entry and its list metadata |
| `GET /v1/export.csv`, `GET /v1/export.jsonl` | every entry, streamed in chunks of 1 000 |
| `GET /health` | `ok` |

`router(published, config)` returns the router and a `Handle`; `Handle::replace` swaps in a new `Published` while requests in flight finish on the old one. Publication and database routes need no token; database routes answer `404` when `Published::catalog` is `None`. Nothing a client sends is logged, searches included. Searches reach the server in the clear; the `/api` page says so and points private screening to the range API.
