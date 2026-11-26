# sanctions-core

Plain data shared by every module. No I/O.

| Type | Guarantees |
| --- | --- |
| `ListId` | 1–32 bytes of `a-z`, `0-9`, `-`, starting with a letter, not ending with `-`; validated on deserialization |
| `Category` | `sanction`, `export_control`, `debarment`, `insolvency`, ordered most severe first |
| `EntryId` | a list id and the publisher's own id (1–64 bytes of ASCII letters, digits, `.` `_` `-` `/` `:`), written `list:local`; parsed at the first `:` |
| `EntityKind` | `person`, `organization`, `vessel`, `aircraft`, `unknown` |
| `Name`, `NameKind` | the publisher's spelling with whitespace collapsed, 1–256 characters; `primary`, `alias` or `weak` |
| `CountryCode` | two ASCII letters, uppercased; not checked against ISO 3166 so that codes for disputed or non-state territories survive |
| `Entry` | public fields, including `since` (listing or opening date), `link` (the publisher's page) and `linked` (`LinkedIdentifier`s from open registers with their source); `tidy()` orders names primary first, keeps one name per text with its strongest kind, sorts and dedups identifiers, countries, programmes and links, and drops links to identifiers the entry already publishes |
| `Identifier`, `IdentifierKind` | normalized on construction and on deserialization; equal identifiers are equal values and have equal keys (rules below) |
| `Key` | `SHA-256(kind ‖ 0x00 ‖ value)`; 64 lowercase hex characters in JSON; `bucket()` is the first 16 bits, `prefix()` its 4 hex characters |
| `Hit` | entry, category, entity kind, match kind, location, strength, `linked`; never the matching value |
| `Policy`, `PolicyRule` | an action per category × direction × exact or approximate; name hits and hits on linked identifiers always use the approximate column, so neither a name nor a link the publisher did not make holds mail; approximate hits below `min_similarity` (default 0.9) do not count; missing fields take defaults |
| `Verdict` | counting hits only, one per entry, location and match kind keeping the strongest, most severe action first; `action` is the most severe, `pass` without hits |

## Identifier normalization

| Kind | Rule | Example |
| --- | --- | --- |
| `email` | trim, strip `<>` and `mailto:`, lowercase, domain to IDNA ASCII; dots and `+` tags kept | `<Jane+X@Bücher.example>` → `jane+x@xn--bcher-kva.example` |
| `domain` | host of a URL or bare name; no scheme (also `https:/` with one slash), user, port, path, trailing dot; lowercase, IDNA ASCII; leading `www.` labels dropped while two labels remain (idempotent); two or more labels; IP addresses and `SHARED_HOSTS` (social networks, messengers, hosting and blog platforms, archives, free mail) with their subdomains refused | `https://www.Example.org:8443/a` → `example.org` |
| `crypto` | strip a URI scheme; 20–128 ASCII letters and digits; lowercase for `0x`, bech32 prefixes (`bc1`, `tb1`, `ltc1`, `bnb1`, `zs1`, `addr1`) and addresses that had a scheme; others kept as written | `0xAbC…` → `0xabc…` |
| `bic` | strip whitespace, uppercase; 4 letters, 2 letters, 2 alphanumerics, optional 3 alphanumerics; `XXX` branch dropped | `exam pl2a xxx` → `EXAMPL2A` |
| `imo` | optional `IMO` prefix; 7 digits with a valid check digit | `IMO 1234567` → `1234567` |
| `lei` | whitespace removed, uppercase; 20 letters and digits with ISO 7064 MOD 97-10 check digits | `5493 001kjtiigc8y1r12` → `5493001KJTIIGC8Y1R12` |
| `registration` | `scheme:number`; scheme is a lowercase country code, `-` and a register name (`gb-crn`, `fr-siren`, `ru-ogrn`, `ru-inn`, `xx-reg`, `xx-tax`); number uppercase without spaces, `-`, `.`, `/`; `gb-crn` pads digits to 8, `fr-siren` wants 9 digits and cuts a SIRET, `ru-ogrn` 13 or 15 digits, `ru-inn` 10 or 12 | `GB-CRN` + `123456` → `gb-crn:00123456` |

Changing any of these rules changes keys, so it needs a new snapshot format version.

## Default policy

| Category | Outbound exact | Outbound approximate | Inbound exact | Inbound approximate |
| --- | --- | --- | --- | --- |
| `sanction` | hold | tag | tag | pass |
| `export_control` | hold | tag | tag | pass |
| `debarment` | tag | tag | tag | pass |
| `insolvency` | tag | tag | tag | pass |

"Approximate" covers every name hit, exact name keys included. On the 2026-11 lists, common names such as "Mohammed Ali" or "Alexander Ivanov" match several listed homonyms each, so name hits on incoming mail are not worth a tag by default.
