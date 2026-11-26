use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::Context as _;
use axum::body::Bytes;
use sanctions_catalog::Catalog;
use sanctions_core::Policy;
use sanctions_engine::Engine;
use sanctions_index_memory::MemoryIndex;
use sanctions_server::{Published, Sealed, ServerConfig};
use sanctions_snapshot::PublicKey;

#[derive(clap::Args)]
pub(crate) struct ServeArgs {
    /// Directory written by `update`.
    #[arg(long)]
    dir: PathBuf,
    /// Address to listen on.
    #[arg(long, default_value = "127.0.0.1:8080")]
    listen: String,
    /// Public key the snapshot must be signed with.
    #[arg(long)]
    public_key: Option<String>,
    /// File holding the bearer token `/v1/check` requires.
    #[arg(long)]
    token_file: Option<PathBuf>,
    /// Publish only: no `/v1/check` and no in-memory name index.
    #[arg(long)]
    no_check: bool,
    /// Leave out the open database: no search, entry pages or exports.
    #[arg(long)]
    no_database: bool,
    /// Policy as JSON for `/v1/check`.
    #[arg(long)]
    policy: Option<PathBuf>,
    /// Seconds between checks for a new snapshot.
    #[arg(long, default_value_t = 300)]
    reload: u64,
}

#[derive(Clone, Copy)]
struct Serve {
    check: bool,
    database: bool,
}

fn load(
    dir: &Path,
    key: Option<&PublicKey>,
    serve: Serve,
    policy: &Policy,
) -> anyhow::Result<Published> {
    let path = dir.join("snapshot.sealed");
    let sealed = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let catalog = Arc::new(Catalog::open(&sealed, key).context("opening the snapshot")?);
    let id = catalog.snapshot().clone();
    let kept = dir.join("history").join(format!("{id}.sealed"));
    let sealed = if fs::metadata(&kept).is_ok_and(|m| m.len() == sealed.len() as u64) {
        drop(sealed);
        Sealed::File(kept)
    } else {
        Sealed::Bytes(Bytes::from(sealed))
    };
    let mut deltas = HashMap::new();
    if let Ok(read) = fs::read_dir(dir.join("deltas")) {
        for e in read.filter_map(Result::ok) {
            let path = e.path();
            if path.extension().is_some_and(|x| x == "delta")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                deltas.insert(stem.to_string(), Bytes::from(fs::read(&path)?));
            }
        }
    }
    tracing::info!(snapshot = %id, entries = catalog.len(), deltas = deltas.len(), "snapshot loaded");
    let lists = catalog.lists().to_vec();
    let range = Arc::new(catalog.range());
    let engine = serve.check.then(|| {
        Engine::new(
            Arc::new(MemoryIndex::with_table(range.clone(), catalog.clone())),
            *policy,
        )
    });
    Ok(Published {
        snapshot: id,
        lists,
        sealed,
        deltas,
        range,
        engine,
        catalog: serve.database.then_some(catalog),
    })
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

pub(crate) async fn run(args: ServeArgs) -> anyhow::Result<()> {
    let key = crate::public_key(args.public_key.as_deref())?;
    let policy: Policy = match &args.policy {
        Some(p) => serde_json::from_slice(&fs::read(p)?).context("policy")?,
        None => Policy::default(),
    };
    let token = args
        .token_file
        .as_deref()
        .map(|p| fs::read_to_string(p).map(|t| t.trim().to_string()))
        .transpose()
        .context("token file")?;
    let serve = Serve {
        check: !args.no_check,
        database: !args.no_database,
    };
    let published = load(&args.dir, key.as_ref(), serve, &policy)?;
    let (app, handle) = sanctions_server::router(
        published,
        ServerConfig {
            token,
            ..ServerConfig::default()
        },
    );
    let snapshot_path = args.dir.join("snapshot.sealed");
    let mut seen = modified(&snapshot_path);
    let dir = args.dir.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(args.reload.max(1)));
        tick.tick().await;
        loop {
            tick.tick().await;
            let now = modified(&snapshot_path);
            if now == seen {
                continue;
            }
            let (dir, policy) = (dir.clone(), policy);
            let loaded =
                tokio::task::spawn_blocking(move || load(&dir, key.as_ref(), serve, &policy)).await;
            match loaded {
                Ok(Ok(p)) => {
                    handle.replace(p).await;
                    seen = now;
                }
                Ok(Err(e)) => tracing::warn!(error = %e, "reload failed; serving the old snapshot"),
                Err(e) => tracing::warn!(error = %e, "reload task failed"),
            }
        }
    });
    let listener = tokio::net::TcpListener::bind(&args.listen)
        .await
        .with_context(|| format!("binding {}", args.listen))?;
    tracing::info!(listen = %args.listen, "serving");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
