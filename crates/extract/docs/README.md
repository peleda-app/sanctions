# sanctions-extract

What a mail reveals about its parties. Pure and bounded.

| Where | What | Location |
| --- | --- | --- |
| `Envelope::mail_from`, `rcpt_to` | email and its domain | `envelope_from`, `envelope_to` |
| `From`, `Sender`, `Reply-To`, `To`, `Cc`, `Bcc` | email and its domain; display name | `from` … `bcc` |
| text and HTML bodies | emails, URL and `www.` hosts, digital currency addresses, BIC codes, `IMO nnnnnnn` | `body` |
| text attachments (`text/*`, such as CSV) | same | `attachment` |

Currency addresses are recognized only by shape: `0x` plus 40 hex, known bech32 prefixes, base58 of 25–35 characters starting with `1 3 L M D X r T t`, and 95 or 106 characters starting with `4` or `8`. Generic base58 such as Solana addresses is not, since it is indistinguishable from encoded blobs. BIC candidates are any token in BIC shape (`CONTRACT` included). That is harmless, because only exact list matches count.

Limits: `MAX_IDENTIFIERS` (256), `MAX_NAMES` (64), `MAX_SCAN_BYTES` (1 MiB) per part, `MAX_PARTS` (32). `truncated` reports a cap reached. A message that does not parse still yields its envelope. Names in signatures and bodies are not extracted.
