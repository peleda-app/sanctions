# Sanctions

An open database of official sanctions, export control and caution lists, and the tools to use it: search it on the web, query it over an API, download it, or screen mail against it.

It rebuilds, from the publishers' own files, the sanctions lists of the United States (OFAC), the European Union, the United Kingdom, Canada and the United Nations, the US Consolidated Screening List of export control lists, Annex IV of EU Regulation 833/2014 (suppliers of Russia's military and industrial complex), World Bank debarments with cross-debarments by other development banks, and companies in insolvency proceedings in the United Kingdom (Companies House) and France (BODACC). Entries keep the publisher's names, identifiers, programmes and dates, plus LEIs and websites linked from GLEIF and Wikidata where the lists give none.

- **Search** at [sanctions.page](https://sanctions.page) by name or by any identifier: company or tax number, LEI, website, email address, BIC, IMO number, digital currency address.
- **API and downloads:** JSON search and entry lookup, full CSV and JSON lines exports, signed snapshots with daily deltas.
- **Screening:** a Rust library, command line tool and HTTP service that turns an incoming or outgoing mail into a verdict of list hits and an action, locally or through a k-anonymity range API that never sees the addresses it checks.

Sanctions is a reference and screening aid, not legal advice. It cannot find parties owned or controlled by listed ones without being listed themselves.

Status: early development. See [docs/PLAN.md](docs/PLAN.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Sanctions by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

List data is not part of this repository; see [NOTICE](NOTICE) for the terms of the lists the binary downloads.
