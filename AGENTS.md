# Agent guide

Read [docs/RULES.md](docs/RULES.md) first: the rules of every repository of the workspace, synced from dojo. Then [docs/PLAN.md](docs/PLAN.md). This file adds what is specific to this repository, for AI agents and humans alike.

Sanctions is an open database of official sanctions, export control and caution lists (insolvency included) and the tools to use it: web search, a JSON API and exports, signed snapshots, and screening of mail through a Rust library, a command line tool and an HTTP service. The same binary runs the public service at `sanctions.page`. One Cargo workspace. Mail is one consumer of the database, not its purpose: keep lists, snapshots and the catalog free of mail-specific assumptions.

Status: early development. Core; the sanctions sources (OFAC SDN and consolidated, EU, UK, Canada, UN); the US Consolidated Screening List; EU Regulation 833/2014 Annex IV; World Bank debarments; UK Companies House and French BODACC insolvencies; links from GLEIF and Wikidata; snapshots with signatures and deltas; the catalog (search, exports); the in-memory and remote indexes; extraction, names, the engine; the HTTP server with web pages; and the binary (`keygen`, `update`, `check`, `serve`, `search`, `show`, `export`) exist. Run `mise run check` before considering a change done.

## Layout

- `crates/*`: Rust libraries, contracts and their implementations
- `apps/sanctions`: the binary, the only place that picks implementations
- `crates/source-*/fixtures`: hand-written files in each publisher's format
- `fuzz/`: cargo-fuzz workspace with a target per decoder of untrusted input (every list format, sealed snapshots and deltas, link registers, mail, identifiers, HTTP requests); `mise run fuzz -- all 30`. Seeds are the source fixtures, `fuzz/inputs` and `fuzz/regressions` (inputs that once failed)
- `docs/`: project-wide docs; every crate and app also has its own `docs/` folder

Crate directories drop the prefix, package names keep it: `crates/source-ofac` is `sanctions-source-ofac`.

## Modules and contracts

- **Contract crates** (`sanctions-source`, `sanctions-index`) hold only traits, the types in their signatures and their error type. No I/O.
- **Implementation crates** are named `<contract>-<kind>` and depend on their contract and `sanctions-core`, never on another implementation.
- **One composition root.** Only `apps/sanctions` depends on implementation crates; the engine receives contracts as `Arc<dyn Trait>` through a builder.
- **Object-safe traits.** Every contract trait is `Send + Sync` and usable as `dyn Trait`; async methods use `#[async_trait]`; no generic parameters on contract methods.
- **Nothing leaks.** No parser, HTTP or crypto library types cross a contract boundary, including in errors.
- **Errors per contract.** One `thiserror` enum per contract; libraries never return `anyhow::Error`; only binaries may use `anyhow`.
- **Conformance tests.** Every contract ships a suite behind its `testing` feature, and every implementation runs it.
- **Guarantees, not mechanics.** Every public trait, method and type gets a doc comment that says what it guarantees: deadlines, what happens on missing data or network failure, concurrency.
- **Small modules.** A crate has one job.
- **Bounded memory.** Every cache, index and buffer has a configured cap; sources are parsed as streams and never loaded whole.

## Docs

Every crate and app has `docs/README.md`: what it does and its public API with guarantees; for a source, the publication it reads, the fields it maps and the ones it drops. A change to behavior or public API updates its docs in the same change.

## Rules

- **English** in every file: code, comments, docs, commit messages.
- **Official sources only.** A list enters only if a government or international organization publishes it under terms that allow reuse (non-commercial reuse is enough: the database is free and non-commercial). Record the licence in the plan and attribution in `NOTICE`. Never bundle OpenSanctions data (CC BY-NC) or lists without clear terms.
- **No real data.** Tests, fixtures and docs use invented entries, addresses on `example.com`/`example.org`, made-up names and made-up identifiers. Fixtures are hand-written in the publisher's format; real list files never enter the repository.
- **Never log content or secrets.** Logs, metrics and trace attributes carry list ids, entry ids, categories, counts and timings, never addresses, names, subjects, bodies or keys.
- **Comments are rare.** Doc comments on the public API are required; inside function bodies, comment only what a reader cannot infer.
- **Tests sit next to the code** in `#[cfg(test)]` modules and never touch the network. The only exceptions are `#[ignore]`d tests against live publications, run by `mise run network`.
- **Dependencies** go in `[workspace.dependencies]` in the root `Cargo.toml`.
- **Commits and PR titles:** one line in Conventional Commits form with the module as scope (`feat(source-ofac): ...`), no body.

## Releases

- Every released artifact is signed and attested, as in `peleda-app/rowboat` (`.github/workflows/publish.yml`; GitHub still names it `peleda-app/skein` until the rename): container images with BuildKit provenance (`mode=max`) and an SBOM, a keyless `cosign sign` of the manifest digest and `actions/attest-build-provenance`; binaries and archives with `SHA256SUMS`, a build provenance attestation and a `cosign sign-blob --bundle` per file; npm packages with `--provenance` through npm trusted publishing; crates through crates.io trusted publishing.
- Publishing runs only in GitHub Actions (environment `release`, `id-token: write`), never from a laptop. Actions are pinned by commit SHA.
