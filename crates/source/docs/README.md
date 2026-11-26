# sanctions-source

The contract for reading one published list. No I/O: the caller fetches the publication and passes a reader.

| Item | Guarantees |
| --- | --- |
| `Source` | `Send + Sync`, object safe; `info()` describes the list; `urls(today)` gives download candidates for publishers whose file names carry a date or whose exports take a date window (default: `info().url`); `headers()` gives request headers the publisher requires and publishes for anonymous access, such as a public API key (default: none); `parse(reader, sink)` streams entries to the sink as each record completes |
| `SourceInfo` | list id, category, publisher, title, download URL, licence |
| `Publication` | the stated publication date (`YYYY-MM-DD`) if the format has one, entries handed out, records skipped (no usable name or identifier, or no id), identifiers dropped by normalization |
| `SourceError` | `Malformed` (wrong format, wrong encoding, cut short), `Read`, `TooManyEntries`, `Stopped` (the sink's own error, returned unchanged); messages never carry record content |
| `Sink` | `FnMut(Entry) -> Result<(), SourceError>`; an error stops the parse |
| `collect` | parses into a `Vec`, for tests and small lists |

Every source guarantees: entries carry the source's list id and unique ids, are tidy and have a name or identifier; the same input gives the same output; malformed, garbage and truncated input give `Malformed` without panicking; memory stays bounded by one record whatever the input size. Entries already handed to the sink before an error are the caller's to discard.

## Testing

Behind the `testing` feature:

- `FakeSource`: a line format (`id|kind|name;alias|kind:value,...` and a closing `END <count>`) for tests of code that consumes sources.
- `conformance(source, publication)`: checks every guarantee above against a valid publication in the source's format, including truncation at the last byte, at half and at a third.
