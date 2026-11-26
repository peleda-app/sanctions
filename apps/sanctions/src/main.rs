//! The Sanctions binary: `keygen`, `update`, `check` and `serve`.

mod link;
mod search;
mod serve;
mod sources;
mod update;

use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, bail};
use clap::{Parser, Subcommand};
use sanctions_core::{Direction, Policy};
use sanctions_engine::Engine;
use sanctions_extract::Envelope;
use sanctions_index::Index;
use sanctions_index_memory::MemoryIndex;
use sanctions_index_remote::{RemoteConfig, RemoteIndex};
use sanctions_snapshot::{PublicKey, SecretKey, Snapshot};

#[derive(Parser)]
#[command(
    name = "sanctions",
    version,
    about = "An open database of sanctions, export control and insolvency lists, and screening for mail"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a signing key for snapshots and print its public key.
    Keygen {
        /// Where to write the secret key (hex). Refuses to overwrite.
        #[arg(long)]
        secret: PathBuf,
    },
    /// Download every list and write a new snapshot, deltas from recent snapshots, and a report.
    Update(update::UpdateArgs),
    /// Screen one message file (`-` reads standard input) and print the verdict.
    Check(CheckArgs),
    /// Serve the web pages and the HTTP API from a directory written by `update`.
    Serve(serve::ServeArgs),
    /// Search a snapshot by name or identifier.
    Search(search::SearchArgs),
    /// Print one entry of a snapshot as JSON.
    Show(search::ShowArgs),
    /// Write every entry of a snapshot as CSV or JSON lines to standard output.
    Export(search::ExportArgs),
}

#[derive(clap::Args)]
struct CheckArgs {
    /// The message, or `-` for standard input.
    message: PathBuf,
    /// `in` for received mail, `out` for mail being sent.
    #[arg(long, value_parser = parse_direction)]
    direction: Direction,
    /// The SMTP `MAIL FROM`.
    #[arg(long)]
    from: Option<String>,
    /// An SMTP `RCPT TO`; repeat for more.
    #[arg(long)]
    rcpt: Vec<String>,
    /// A sealed snapshot to screen against.
    #[arg(long, conflicts_with = "remote")]
    snapshot: Option<PathBuf>,
    /// A range API base URL, such as `https://sanctions.page`, to screen against instead.
    #[arg(long)]
    remote: Option<String>,
    /// Public key the snapshot must be signed with.
    #[arg(long)]
    public_key: Option<String>,
    /// Policy as JSON; defaults hold outgoing mail on exact sanction and export control hits.
    #[arg(long)]
    policy: Option<PathBuf>,
}

pub(crate) fn parse_direction(s: &str) -> Result<Direction, String> {
    match s {
        "in" | "inbound" => Ok(Direction::Inbound),
        "out" | "outbound" => Ok(Direction::Outbound),
        _ => Err("expected in or out".into()),
    }
}

pub(crate) fn public_key(arg: Option<&str>) -> anyhow::Result<Option<PublicKey>> {
    arg.map(|k| k.parse::<PublicKey>().context("public key"))
        .transpose()
}

pub(crate) fn read_snapshot(path: &Path, key: Option<&PublicKey>) -> anyhow::Result<Snapshot> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    Snapshot::open(&bytes, key).with_context(|| format!("opening {}", path.display()))
}

pub(crate) fn open_catalog(
    path: &Path,
    key: Option<&PublicKey>,
) -> anyhow::Result<sanctions_catalog::Catalog> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    sanctions_catalog::Catalog::open(&bytes, key)
        .with_context(|| format!("opening {}", path.display()))
}

fn keygen(secret: &Path) -> anyhow::Result<()> {
    if secret.exists() {
        bail!("{} exists; not overwriting a key", secret.display());
    }
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| anyhow::anyhow!("no randomness: {e}"))?;
    let key = SecretKey::from_seed(seed);
    write_private(secret, format!("{}\n", key.to_hex()).as_bytes())?;
    println!("{}", key.public());
    Ok(())
}

fn write_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    file.write_all(bytes)?;
    Ok(())
}

async fn check(args: CheckArgs) -> anyhow::Result<()> {
    let mut message = Vec::new();
    if args.message.as_os_str() == "-" {
        std::io::stdin().read_to_end(&mut message)?;
    } else {
        message = std::fs::read(&args.message)
            .with_context(|| format!("reading {}", args.message.display()))?;
    }
    let policy: Policy = match &args.policy {
        Some(p) => serde_json::from_slice(&std::fs::read(p)?).context("policy")?,
        None => Policy::default(),
    };
    let index: Arc<dyn Index> = match (&args.snapshot, &args.remote) {
        (Some(path), _) => {
            let key = public_key(args.public_key.as_deref())?;
            Arc::new(MemoryIndex::from_catalog(Arc::new(open_catalog(
                path,
                key.as_ref(),
            )?)))
        }
        (None, Some(url)) => Arc::new(RemoteIndex::new(RemoteConfig::new(url.clone()))?),
        (None, None) => bail!("give --snapshot or --remote"),
    };
    let envelope = Envelope {
        mail_from: args.from,
        rcpt_to: args.rcpt,
    };
    let report = Engine::new(index, policy)
        .check(args.direction, &envelope, &message)
        .await?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    match Cli::parse().command {
        Command::Keygen { secret } => keygen(&secret),
        Command::Update(args) => update::run(args).await,
        Command::Check(args) => check(args).await,
        Command::Serve(args) => serve::run(args).await,
        Command::Search(args) => search::search(args),
        Command::Show(args) => search::show(args),
        Command::Export(args) => search::export(args),
    }
}
