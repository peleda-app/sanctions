# sanctions-names

Name normalization, exact name keys and similarity. Pure functions, no I/O.

| Item | Guarantees |
| --- | --- |
| `tokens(name)` | at most 1 KiB read and 16 tokens kept; transliterated to ASCII (`deunicode`), lowercased, split on anything but letters and digits, apostrophes removed inside words; legal forms (`llc`, `ooo`, `gmbh`…), particles (`al`, `bin`, `von`…) and one-letter initials dropped unless nothing would be left |
| `name_key(name)` | distinct tokens sorted and joined by one space; `None` below `MIN_KEY_TOKENS` (2), since one word alone matches too much |
| `key(name)` | `Key::of_name(name_key)`, the key the snapshot and range API use for names |
| `jaro_winkler(a, b)` | standard Jaro-Winkler with a prefix of up to 4, between 0 and 1 |
| `similarity(a, b)` | the lower of both directions of Monge-Elkan over Jaro-Winkler: each name must cover the other, so "Ali Example" inside "Ali Example Hassan Rahimi" scores low; symmetric; 1 for equal token sets, 0 if either is empty |

`"ООО «Пример Трейдинг»"` gives `primer treiding`; `"EXAMPLE, Jane"` and `"jane example"` share a key; `"Example Trading Ltd"` and `"THE EXAMPLE TRADING LIMITED"` share a key.
