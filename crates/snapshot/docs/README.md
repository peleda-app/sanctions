# sanctions-snapshot

Snapshots of every list, signed deltas, and the range buckets the hosted service publishes. No I/O.

| Item | Guarantees |
| --- | --- |
| `Snapshot` | `format` (`FORMAT` = 1), `created`, lists sorted by id, entries tidy, sorted by id and unique; `new` refuses entries of undescribed lists; the body is canonical JSON, so equal content gives equal bytes |
| `SnapshotId` | SHA-256 of the body, hex |
| `ListMeta` | list, category, publisher, title, URL, licence, stated publication date, download time, entry count |
| `seal(key)` / `open(bytes, trusted)` | `sanctions-snapshot/1\n`, then `ed25519 <hex signature>` or `unsigned`, then the body; with a trusted key the signature must verify over the body (`verify_strict`), else `BadSignature`; without one the signature line is not checked; the format version must match |
| `open_each(bytes, trusted, each)` | like `open`, but hands entries to a callback one at a time and returns a `SnapshotHead` (id, created, lists); the body must be canonical (lists before entries, entries strictly sorted), else `Malformed`; peak memory is the sealed bytes plus one entry |
| `seal_with_id(key)` | the sealed bytes and the id from one serialization of the body |
| `delta_from_sealed(id, older, trusted)` | the delta from a sealed older snapshot, merged by id as a stream; equal to `open(older)?.delta_to(self)` without holding the older entries |
| `Delta` | from-id, to-id, the newer lists, removed ids, new or changed entries; `apply` refuses a delta that does not start at this snapshot or does not end at the id it names (`DeltaMismatch`), so a forged or partial delta cannot slip through |
| `SecretKey`, `PublicKey` | ed25519; the secret from 32 caller-supplied random bytes, stored as hex, never printed by `Debug`; the public key as 64 hex characters |
| `keys()` | one `KeyedHit` per identifier, per linked identifier (`RangeHit::linked` set) and per exact name key of primary and alias names (weak aliases and one-word names left out) |
| `RangeTable` | keys grouped into 65 536 buckets by their first 16 bits, held as one sorted key array with flat hit offsets; `lookup` by binary search; `response(bucket)` is the bucket as JSON padded with spaces to a multiple of `RANGE_RESPONSE_BLOCK` (4 KiB) |

The 2026-11 lists give a 14.7 MB sealed snapshot of 45 837 entries and 87 363 keys; the largest bucket holds a handful of keys, so every response is one 4 KiB block.
