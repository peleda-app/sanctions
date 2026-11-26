use std::{
    collections::HashMap,
    fs,
    io::{BufReader, Read as _},
    path::Path,
    time::Duration,
};

use anyhow::{Context as _, bail};
use sanctions_core::{Entry, EntryId, LinkedIdentifier};
use sanctions_link::{
    GLEIF_BIC_LEI_URL, Gleif, LABELS_BATCH, Labels, LinkStats, WIKIDATA_QUERY, WIKIDATA_SPARQL_URL,
    Wikidata, labels_query,
};
use sanctions_snapshot::Snapshot;

const MAX_REGISTER: u64 = 256 * 1024 * 1024;

fn client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .user_agent(concat!(
            "sanctions/",
            env!("CARGO_PKG_VERSION"),
            " (https://sanctions.page)"
        ))
        .build()?)
}

async fn sparql(client: &reqwest::Client, query: &str) -> anyhow::Result<Vec<u8>> {
    let mut response = client
        .post(WIKIDATA_SPARQL_URL)
        .header("Accept", "text/csv")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(format!("query={}", form_encode(query)))
        .send()
        .await?
        .error_for_status()?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        body.extend_from_slice(&chunk);
        if body.len() as u64 > MAX_REGISTER {
            bail!("SPARQL answer larger than {MAX_REGISTER} bytes");
        }
    }
    if body.starts_with(b"SPARQL-QUERY") || body.windows(9).any(|w| w == b"Exception") {
        bail!("SPARQL query failed or timed out");
    }
    Ok(body)
}

fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn gleif_from_zip(path: &Path) -> anyhow::Result<Gleif> {
    let file = fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("GLEIF zip")?;
    let mut csv = archive.by_index(0).context("GLEIF zip entry")?;
    let mut text = Vec::new();
    (&mut csv)
        .take(MAX_REGISTER)
        .read_to_end(&mut text)
        .context("reading GLEIF CSV")?;
    Ok(Gleif::parse(&mut BufReader::new(&text[..]))?)
}

pub(crate) async fn registers(
    cache: &Path,
    entries: &[Entry],
    inputs: &std::collections::BTreeMap<String, std::path::PathBuf>,
) -> anyhow::Result<(Gleif, Wikidata, Labels)> {
    let client = client()?;
    let gleif_path = match inputs.get("gleif") {
        Some(p) => p.clone(),
        None => {
            let p = cache.join("gleif-bic-lei.zip");
            crate::update::download(GLEIF_BIC_LEI_URL, &p).await?;
            p
        }
    };
    let gleif = tokio::task::spawn_blocking(move || gleif_from_zip(&gleif_path)).await??;
    let wikidata_csv = match inputs.get("wikidata") {
        Some(p) => fs::read(p).with_context(|| format!("reading {}", p.display()))?,
        None => {
            let body = sparql(&client, WIKIDATA_QUERY).await.context("Wikidata")?;
            fs::write(cache.join("wikidata.csv"), &body)?;
            body
        }
    };
    let wikidata = Wikidata::parse(&mut &wikidata_csv[..])?;
    drop(wikidata_csv);
    let candidates = wikidata.candidates(entries, Some(&gleif));
    let mut labels = Labels::default();
    for batch in candidates.chunks(LABELS_BATCH) {
        let body = sparql(&client, &labels_query(batch))
            .await
            .context("Wikidata labels")?;
        labels.parse(&mut &body[..])?;
    }
    tracing::info!(
        gleif = gleif.len(),
        wikidata = wikidata.len(),
        candidates = candidates.len(),
        labelled = labels.len(),
        "registers read"
    );
    Ok((gleif, wikidata, labels))
}

pub(crate) fn carry_over(entries: &mut [Entry], previous: Option<&Snapshot>) -> u64 {
    let Some(prev) = previous else { return 0 };
    let old: HashMap<&EntryId, &Vec<LinkedIdentifier>> = prev
        .entries
        .iter()
        .filter(|e| !e.linked.is_empty())
        .map(|e| (&e.id, &e.linked))
        .collect();
    let mut carried = 0;
    for e in entries.iter_mut() {
        if let Some(l) = old.get(&e.id) {
            e.linked = (*l).clone();
            e.tidy();
            carried += 1;
        }
    }
    carried
}

pub(crate) fn report(stats: &LinkStats) -> serde_json::Value {
    serde_json::json!({
        "status": "fresh",
        "gleif": stats.gleif,
        "wikidata": stats.wikidata,
        "entries": stats.entries,
        "rejected_by_name": stats.rejected_by_name,
    })
}
