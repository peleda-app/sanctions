# sanctions-index-remote

An index over the hosted range API (`GET {base}/v1/range/{prefix}`).

- The client groups keys by bucket and sends only the 4 hex characters of each bucket. It fetches the buckets of one lookup concurrently and compares full keys itself. The service never sees a key, address, domain, wallet or name.
- Answers are refused (`Invalid`) when they name another prefix, hold a key of another bucket, do not parse, or exceed `MAX_RESPONSE` (1 MiB).
- A non-success status gives `Unavailable`; the per-request deadline (default 5 s) gives `Timeout`.
- Buckets are cached for `cache_ttl` (default 1 h), at most `cache_cap` (default 4 096, about 16 MB). The oldest bucket is evicted first.
- Exact keys only: `ranks_names()` is false and `search_names` returns nothing. Exact name keys still work through `lookup`.

Tests run the real `sanctions-server` router on a loopback port.
