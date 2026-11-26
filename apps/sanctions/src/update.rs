use std::{
    collections::BTreeMap,
    fs,
    io::{BufReader, Write as _},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, bail};
use sanctions_core::Entry;
use sanctions_snapshot::{ListMeta, SecretKey, Snapshot, SnapshotId};
use sanctions_source::{Publication, Source};
use serde_json::json;

const MAX_DOWNLOAD: u64 = 1024 * 1024 * 1024;

#[derive(clap::Args)]
pub(crate) struct UpdateArgs {
    /// Output directory: `snapshot.sealed`, `history/`, `deltas/`, `cache/`, `report.json`.
    #[arg(long)]
    out: PathBuf,
    /// Secret key to sign the snapshot and deltas with; unsigned without it.
    #[arg(long)]
    secret: Option<PathBuf>,
    /// Only refresh these lists; the others are carried over from the previous snapshot.
    #[arg(long)]
    only: Vec<String>,
    /// Read a list from a local file instead of downloading it: `LIST=PATH`.
    #[arg(long, value_parser = parse_input)]
    input: Vec<(String, PathBuf)>,
    /// Snapshots kept in `history/`; deltas are published from each of them.
    #[arg(long, default_value_t = 7)]
    keep: usize,
    /// Do not link entries to LEIs and websites from GLEIF and Wikidata; keep the links of the
    /// previous snapshot instead.
    #[arg(long)]
    no_link: bool,
}

fn parse_input(s: &str) -> Result<(String, PathBuf), String> {
    let (list, path) = s.split_once('=').ok_or("expected LIST=PATH")?;
    Ok((list.to_string(), PathBuf::from(path)))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(&tmp, path).with_context(|| format!("renaming to {}", path.display()))?;
    Ok(())
}

pub(crate) fn today(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

const DOWNLOAD_ATTEMPTS: u32 = 3;

async fn download_first(
    urls: &[String],
    headers: &[(String, String)],
    to: &Path,
) -> anyhow::Result<String> {
    let mut last = None;
    for attempt in 0..DOWNLOAD_ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(5 * u64::from(attempt))).await;
        }
        for url in urls {
            match download_with(url, headers, to).await {
                Ok(()) => return Ok(url.clone()),
                Err(e) => {
                    tracing::debug!(error = %e, attempt, "download candidate failed");
                    last = Some(e);
                }
            }
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("no download URL")))
}

pub(crate) async fn download(url: &str, to: &Path) -> anyhow::Result<()> {
    download_with(url, &[], to).await
}

async fn download_with(url: &str, headers: &[(String, String)], to: &Path) -> anyhow::Result<()> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(900))
        .user_agent(concat!("sanctions/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let mut request = client.get(url);
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let mut response = request.send().await?.error_for_status()?;
    if response.status() != reqwest::StatusCode::OK {
        bail!("answered {} instead of 200", response.status());
    }
    let tmp = to.with_extension("part");
    let mut file = fs::File::create(&tmp)?;
    let mut total = 0u64;
    while let Some(chunk) = response.chunk().await? {
        total += chunk.len() as u64;
        if total > MAX_DOWNLOAD {
            bail!("download larger than {MAX_DOWNLOAD} bytes");
        }
        file.write_all(&chunk)?;
    }
    if total == 0 {
        bail!("empty answer");
    }
    file.sync_all()?;
    fs::rename(&tmp, to)?;
    Ok(())
}

async fn parse(
    source: Box<dyn Source>,
    path: PathBuf,
) -> anyhow::Result<(Box<dyn Source>, Publication, Vec<Entry>)> {
    tokio::task::spawn_blocking(move || {
        let file = fs::File::open(&path).with_context(|| format!("opening {}", path.display()))?;
        let mut reader = BufReader::with_capacity(1 << 16, file);
        let (publication, entries) = sanctions_source::collect(source.as_ref(), &mut reader)?;
        Ok((source, publication, entries))
    })
    .await?
}

pub(crate) async fn run(args: UpdateArgs) -> anyhow::Result<()> {
    for dir in ["cache", "history", "deltas"] {
        fs::create_dir_all(args.out.join(dir))?;
    }
    let secret = args
        .secret
        .as_deref()
        .map(|p| -> anyhow::Result<SecretKey> { Ok(SecretKey::from_hex(&fs::read_to_string(p)?)?) })
        .transpose()
        .context("secret key")?;
    let public = secret.as_ref().map(SecretKey::public);
    let current = args.out.join("snapshot.sealed");
    let mut previous = if current.exists() {
        Some(crate::read_snapshot(&current, public.as_ref())?)
    } else {
        None
    };
    let inputs: BTreeMap<String, PathBuf> = args.input.into_iter().collect();

    let mut lists: Vec<ListMeta> = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    let mut report = Vec::new();
    let mut refreshed = Vec::new();
    for source in crate::sources::all() {
        let info = source.info().clone();
        let id = info.list.as_str().to_string();
        if !args.only.is_empty() && !args.only.contains(&id) {
            continue;
        }
        let fetched = now();
        let urls = source.urls(&today(fetched));
        let headers = source.headers();
        let result = async {
            let (path, url) = match inputs.get(&id) {
                Some(p) => (p.clone(), info.url.clone()),
                None => {
                    let p = args.out.join("cache").join(format!("{id}.download"));
                    let url = download_first(&urls, &headers, &p).await?;
                    (p, url)
                }
            };
            parse(source, path).await.map(|r| (r, url))
        }
        .await;
        match result {
            Ok(((_, publication, mut list_entries), url)) => {
                let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
                for e in &list_entries {
                    for i in &e.identifiers {
                        *by_kind.entry(i.kind().as_str()).or_default() += 1;
                    }
                }
                tracing::info!(list = %id, entries = publication.entries, "list read");
                report.push(json!({
                    "list": id,
                    "status": "fresh",
                    "published": publication.published,
                    "entries": publication.entries,
                    "skipped_records": publication.skipped_records,
                    "skipped_identifiers": publication.skipped_identifiers,
                    "identifiers": by_kind,
                }));
                lists.push(ListMeta {
                    list: info.list.clone(),
                    category: info.category,
                    publisher: info.publisher.clone(),
                    title: info.title.clone(),
                    url,
                    license: info.license.clone(),
                    published: publication.published,
                    fetched,
                    entries: publication.entries,
                });
                entries.append(&mut list_entries);
                refreshed.push(info.list.clone());
            }
            Err(e) => {
                tracing::warn!(list = %id, error = %e, "list failed; keeping the previous copy");
                report.push(json!({ "list": id, "status": "failed", "error": e.to_string() }));
            }
        }
    }
    if let Some(prev) = &previous {
        for meta in &prev.lists {
            if refreshed.contains(&meta.list) {
                continue;
            }
            lists.push(meta.clone());
            entries.extend(
                prev.entries
                    .iter()
                    .filter(|e| e.id.list() == &meta.list)
                    .cloned(),
            );
            report.push(
                json!({ "list": meta.list, "status": "carried", "published": meta.published }),
            );
        }
    }
    if lists.is_empty() {
        bail!("no list could be read");
    }
    let linking = if args.no_link {
        let carried = crate::link::carry_over(&mut entries, previous.as_ref());
        json!({ "status": "carried", "entries": carried })
    } else {
        match crate::link::registers(&args.out.join("cache"), &entries, &inputs).await {
            Ok((gleif, wikidata, labels)) => {
                let stats =
                    sanctions_link::link(&mut entries, Some(&gleif), Some((&wikidata, &labels)));
                tracing::info!(
                    entries = stats.entries,
                    gleif = stats.gleif,
                    wikidata = stats.wikidata,
                    rejected = stats.rejected_by_name,
                    "entries linked"
                );
                crate::link::report(&stats)
            }
            Err(e) => {
                tracing::warn!(error = %e, "linking failed; keeping the previous links");
                let carried = crate::link::carry_over(&mut entries, previous.as_ref());
                json!({ "status": "failed", "error": e.to_string(), "entries": carried })
            }
        }
    };
    let snapshot = Snapshot::new(now(), lists, entries)?;
    let unchanged = previous.take().is_some_and(|p| {
        p.entries == snapshot.entries
            && p.lists.len() == snapshot.lists.len()
            && p.lists
                .iter()
                .zip(&snapshot.lists)
                .all(|(a, b)| a.published == b.published)
    });
    let (sealed, id) = snapshot.seal_with_id(secret.as_ref());
    let summary = json!({
        "snapshot": id,
        "entries": snapshot.entries.len(),
        "keys": sanctions_snapshot::keys_of(&snapshot.entries).len(),
        "lists": report,
        "links": linking,
    });
    write_atomic(
        &args.out.join("report.json"),
        serde_json::to_string_pretty(&summary)?.as_bytes(),
    )?;
    if unchanged {
        println!("{}", serde_json::to_string_pretty(&summary)?);
        tracing::info!("no list changed; snapshot kept");
        return Ok(());
    }
    write_atomic(
        &args.out.join("history").join(format!("{id}.sealed")),
        &sealed,
    )?;
    write_atomic(&current, &sealed)?;
    drop(sealed);
    publish_deltas(&args.out, &snapshot, &id, secret.as_ref(), args.keep)?;
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(())
}

fn publish_deltas(
    out: &Path,
    snapshot: &Snapshot,
    id: &SnapshotId,
    secret: Option<&SecretKey>,
    keep: usize,
) -> anyhow::Result<()> {
    let id_text = id.to_string();
    let mut history: Vec<(SystemTime, PathBuf)> = fs::read_dir(out.join("history"))?
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "sealed"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    history.sort_by_key(|h| std::cmp::Reverse(h.0));
    let public = secret.map(SecretKey::public);
    let mut kept = vec![id_text.clone()];
    for (i, (_, path)) in history.iter().enumerate() {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        if stem == id_text {
            continue;
        }
        if i > keep {
            fs::remove_file(path)?;
            continue;
        }
        let delta = fs::read(path)
            .map_err(anyhow::Error::from)
            .and_then(|old| Ok(snapshot.delta_from_sealed(id, &old, public.as_ref())?));
        match delta {
            Ok(delta) => {
                write_atomic(
                    &out.join("deltas").join(format!("{stem}.delta")),
                    &delta.seal(secret),
                )?;
                kept.push(stem);
            }
            Err(e) => tracing::warn!(error = %e, "skipping an unreadable history snapshot"),
        }
    }
    for e in fs::read_dir(out.join("deltas"))?.filter_map(Result::ok) {
        let stem = e
            .path()
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        if !kept.contains(&stem) {
            fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn civil_dates() {
        assert_eq!(super::today(0), "1970-01-01");
        assert_eq!(super::today(951_782_400), "2000-02-29");
        assert_eq!(super::today(1_795_392_000 + 86_399), "2026-11-23");
    }
}
