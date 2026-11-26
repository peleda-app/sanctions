use std::{io::Write as _, path::PathBuf};

use anyhow::Context as _;
use sanctions_catalog::{Catalog, Matched, Query};
use sanctions_core::{Category, CountryCode, EntityKind, EntryId, ListId};

#[derive(clap::Args)]
pub(crate) struct SnapshotArgs {
    /// The sealed snapshot.
    #[arg(long)]
    snapshot: PathBuf,
    /// Public key the snapshot must be signed with.
    #[arg(long)]
    public_key: Option<String>,
}

impl SnapshotArgs {
    fn catalog(&self) -> anyhow::Result<Catalog> {
        let key = crate::public_key(self.public_key.as_deref())?;
        crate::open_catalog(&self.snapshot, key.as_ref())
    }
}

fn word<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(s.to_string())).map_err(|e| e.to_string())
}

#[derive(clap::Args)]
pub(crate) struct SearchArgs {
    /// A name or part of one, or an identifier: company or tax number, LEI, domain, email, BIC,
    /// IMO, digital currency address.
    text: Vec<String>,
    #[command(flatten)]
    snapshot: SnapshotArgs,
    /// Only this list.
    #[arg(long)]
    list: Option<ListId>,
    /// Only this category: sanction, export_control, debarment, insolvency.
    #[arg(long, value_parser = word::<Category>)]
    category: Option<Category>,
    /// Only this kind: person, organization, vessel, aircraft, unknown.
    #[arg(long, value_parser = word::<EntityKind>)]
    kind: Option<EntityKind>,
    /// Only entries linked to this country.
    #[arg(long, value_parser = |s: &str| CountryCode::new(s).map_err(|e| e.to_string()))]
    country: Option<CountryCode>,
    /// Results to print.
    #[arg(long, default_value_t = 20)]
    limit: usize,
    /// Print the results as JSON.
    #[arg(long)]
    json: bool,
}

pub(crate) fn search(args: SearchArgs) -> anyhow::Result<()> {
    let catalog = args.snapshot.catalog()?;
    let query = Query {
        text: args.text.join(" "),
        list: args.list,
        category: args.category,
        kind: args.kind,
        country: args.country,
        offset: 0,
        limit: args.limit,
    };
    let results = catalog.search(&query);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&results)?);
        return Ok(());
    }
    let mut out = std::io::stdout().lock();
    for f in &results.results {
        let e = &f.entry;
        let name = e.primary_name().map(|n| n.text()).unwrap_or("(no name)");
        let why = match &f.matched {
            Matched::Identifier { identifier, linked } => {
                format!("{identifier}{}", if *linked { " (linked)" } else { "" })
            }
            Matched::Name { name, score } => format!("name {score:.2}: {name}"),
            Matched::Filter => String::new(),
        };
        writeln!(out, "{}\t{}\t{}\t{}", e.id, word_of(&e.category), name, why)?;
    }
    writeln!(
        out,
        "{} of {} results",
        results.results.len(),
        results.total
    )?;
    Ok(())
}

fn word_of<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

#[derive(clap::Args)]
pub(crate) struct ShowArgs {
    /// The entry id, such as `us-ofac-sdn:12345`.
    id: EntryId,
    #[command(flatten)]
    snapshot: SnapshotArgs,
}

pub(crate) fn show(args: ShowArgs) -> anyhow::Result<()> {
    let catalog = args.snapshot.catalog()?;
    let entry = catalog
        .get(&args.id)
        .with_context(|| format!("no entry {}", args.id))?;
    let body = serde_json::json!({
        "entry": entry,
        "list": catalog.list(entry.id.list()),
    });
    println!("{}", serde_json::to_string_pretty(&body)?);
    Ok(())
}

#[derive(clap::Args)]
pub(crate) struct ExportArgs {
    #[command(flatten)]
    snapshot: SnapshotArgs,
    /// `csv` or `jsonl`.
    #[arg(long, default_value = "csv")]
    format: String,
}

pub(crate) fn export(args: ExportArgs) -> anyhow::Result<()> {
    let catalog = args.snapshot.catalog()?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    match args.format.as_str() {
        "csv" => sanctions_catalog::write_csv(&mut out, &catalog, 0..catalog.len(), true)?,
        "jsonl" => sanctions_catalog::write_jsonl(&mut out, &catalog, 0..catalog.len())?,
        other => anyhow::bail!("unknown format {other:?}; use csv or jsonl"),
    }
    out.flush()?;
    Ok(())
}
