# sanctions-index

The index contract: which entries a set of keys or names points at.

| Item | Guarantees |
| --- | --- |
| `Index::lookup(keys)` | at most `MAX_KEYS_PER_LOOKUP` (512) keys, else `TooMany`; returns exactly the asked keys that point at entries, each once; never a hit for a key not asked |
| `Index::search_names(names, min)` | approximate matches with similarity ≥ `min`, best first per query name; an index that cannot rank names returns nothing |
| `Index::ranks_names()` | whether `search_names` can return anything |
| `KeyMatch`, `NameMatch`, `RangeHit` | ids, categories, entity and match kinds; never names or identifier values |
| `IndexError` | `Unavailable`, `Timeout`, `Invalid` (a broken or foreign answer), `TooMany`; messages carry no keys or values |

`Send + Sync`, object safe, async through `async_trait`.

## Testing

Behind `testing`: `fixture()` (a snapshot of invented entries, two of them sharing an email) and `conformance(index, ranks_names)`.
