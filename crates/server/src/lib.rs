//! The HTTP API and web pages: an open, searchable database of the lists; screening for a mail
//! server; and publication of signed snapshots, deltas and range buckets.
//!
//! | Page | What |
//! | --- | --- |
//! | `GET /` | search box and overview |
//! | `GET /search?q=…` | results; same filters as `/v1/search` |
//! | `GET /entry/{id}` | one entry with its provenance |
//! | `GET /lists`, `GET /api` | sources and licences; API and downloads |
//!
//! | Route | Request | Response |
//! | --- | --- | --- |
//! | `POST /v1/check` | the raw message as the body; `direction` (`in` or `out`), `from` (empty for the null sender) and `rcpt` (repeat) in the query | the report as JSON; `503` when the index fails |
//! | `GET /v1/range/{prefix}` | 4 lowercase hex characters | the bucket as JSON, padded to a multiple of 4 KiB |
//! | `GET /v1/snapshot` | | the sealed, signed snapshot |
//! | `GET /v1/delta/{from}` | a snapshot id | the sealed delta from it to the current snapshot; `404` when none is kept |
//! | `GET /v1/lists` | | the current snapshot id and list metadata |
//! | `GET /v1/search` | `q`, `list`, `category`, `kind`, `country`, `limit`, `offset` | results as JSON |
//! | `GET /v1/entries/{id}` | an entry id | the entry and its list metadata; `404` when unknown |
//! | `GET /v1/export.csv`, `GET /v1/export.jsonl` | | every entry, streamed |
//! | `GET /health` | | `ok` |
//!
//! Only `/v1/check` needs the token, if one is configured; publication and search are public.
//! Database routes answer `404` when the server runs without a catalog. Unknown query keys and
//! malformed values get `400`, bodies over the limit `413`. Nothing that a client sends is
//! logged: not the message, not the envelope, not the range prefix, not a search.

mod html;

use std::{collections::HashMap, sync::Arc};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path, RawQuery, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use sanctions_catalog::{Catalog, MAX_LIMIT, Query};
use sanctions_core::{Category, CountryCode, Direction, EntityKind, EntryId, ListId};
use sanctions_engine::Engine;
use sanctions_extract::Envelope;
use sanctions_snapshot::{ListMeta, RangeTable, SnapshotId};
use serde::Serialize;
use tokio::sync::RwLock;

/// Default largest accepted message, in bytes.
pub const DEFAULT_MAX_MESSAGE: usize = 25 * 1024 * 1024;

/// What the server publishes; replaced as a whole when a new snapshot is built.
pub struct Published {
    /// The current snapshot's id.
    pub snapshot: SnapshotId,
    /// Its lists.
    pub lists: Vec<ListMeta>,
    /// The sealed snapshot.
    pub sealed: Sealed,
    /// Sealed deltas to the current snapshot, by the id they start from.
    pub deltas: HashMap<String, Bytes>,
    /// The range buckets.
    pub range: Arc<RangeTable>,
    /// The engine for `/v1/check`, over an index of the same snapshot; `None` to publish only.
    pub engine: Option<Engine>,
    /// The open database of the same snapshot, for search, entry pages and exports; `None` to
    /// leave them out.
    pub catalog: Option<Arc<Catalog>>,
}

/// Where `GET /v1/snapshot` reads the sealed snapshot from.
#[derive(Debug, Clone)]
pub enum Sealed {
    /// Bytes held in memory.
    Bytes(Bytes),
    /// A file read for each request, so a large snapshot is not held in memory. It must not
    /// change while published; a request that finds it gone answers `503`.
    File(std::path::PathBuf),
}

/// Server settings.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Bearer token `/v1/check` requires, if any.
    pub token: Option<String>,
    /// Largest accepted message, in bytes.
    pub max_message: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig {
            token: None,
            max_message: DEFAULT_MAX_MESSAGE,
        }
    }
}

/// A handle to replace what the server publishes while it runs.
#[derive(Clone)]
pub struct Handle(Arc<RwLock<Arc<Published>>>);

impl Handle {
    /// Swaps in a new publication; requests in flight finish with the old one.
    pub async fn replace(&self, published: Published) {
        *self.0.write().await = Arc::new(published);
    }

    async fn current(&self) -> Arc<Published> {
        self.0.read().await.clone()
    }
}

#[derive(Clone)]
struct AppState {
    handle: Handle,
    token: Option<Arc<str>>,
}

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(ErrorBody {
            error: message.into(),
        }),
    )
        .into_response()
}

/// The router and a handle to update what it publishes.
pub fn router(published: Published, config: ServerConfig) -> (Router, Handle) {
    let handle = Handle(Arc::new(RwLock::new(Arc::new(published))));
    let state = AppState {
        handle: handle.clone(),
        token: config.token.map(Arc::from),
    };
    let check_routes = Router::new()
        .route("/v1/check", post(check))
        .route_layer(middleware::from_fn_with_state(state.clone(), authorize))
        .layer(DefaultBodyLimit::max(config.max_message));
    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/", get(home_page))
        .route("/search", get(search_page))
        .route("/entry/{*id}", get(entry_page))
        .route("/lists", get(lists_page))
        .route("/api", get(|| async { html_response(html::api()) }))
        .route("/v1/search", get(search_json))
        .route("/v1/entries/{*id}", get(entry_json))
        .route("/v1/export.csv", get(export_csv))
        .route("/v1/export.jsonl", get(export_jsonl))
        .route("/v1/range/{prefix}", get(range))
        .route("/v1/snapshot", get(snapshot))
        .route("/v1/delta/{from}", get(delta))
        .route("/v1/lists", get(lists))
        .merge(check_routes)
        .with_state(state);
    (router, handle)
}

fn equal_in_constant_time(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn authorize(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if let Some(token) = &state.token {
        let given = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or_default();
        if !equal_in_constant_time(given.as_bytes(), token.as_bytes()) {
            return error(StatusCode::UNAUTHORIZED, "missing or wrong token");
        }
    }
    next.run(request).await
}

fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match (hex_value(b[i + 1]), hex_value(b[i + 2])) {
                (Some(hi), Some(lo)) => {
                    out.push(hi << 4 | lo);
                    i += 2;
                }
                _ => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query(query: Option<&str>) -> Result<(Direction, Envelope), String> {
    let mut direction = None;
    let mut envelope = Envelope::default();
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|p| !p.is_empty())
    {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = percent_decode(value);
        match percent_decode(key).as_str() {
            "direction" => {
                direction = Some(match value.as_str() {
                    "in" | "inbound" => Direction::Inbound,
                    "out" | "outbound" => Direction::Outbound,
                    _ => return Err("direction must be in or out".into()),
                })
            }
            "from" => envelope.mail_from = Some(value),
            "rcpt" => envelope.rcpt_to.push(value),
            other => return Err(format!("unknown query parameter {other:?}")),
        }
    }
    let direction = direction.ok_or("direction is required")?;
    Ok((direction, envelope))
}

async fn check(State(state): State<AppState>, RawQuery(query): RawQuery, body: Bytes) -> Response {
    let (direction, envelope) = match parse_query(query.as_deref()) {
        Ok(q) => q,
        Err(message) => return error(StatusCode::BAD_REQUEST, message),
    };
    let published = state.handle.current().await;
    let Some(engine) = &published.engine else {
        return error(StatusCode::NOT_FOUND, "checking is not enabled");
    };
    match engine.check(direction, &envelope, &body).await {
        Ok(report) => {
            tracing::debug!(action = %report.verdict.action, hits = report.verdict.hits.len(), "checked");
            Json(report).into_response()
        }
        Err(e) => {
            tracing::warn!(error = %e, "check failed");
            error(StatusCode::SERVICE_UNAVAILABLE, e.to_string())
        }
    }
}

fn bytes_response(content_type: &'static str, body: Bytes, cache: &'static str) -> Response {
    let mut r = body.into_response();
    let headers = r.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    r
}

async fn range(State(state): State<AppState>, Path(prefix): Path<String>) -> Response {
    let valid = prefix.len() == 4
        && prefix
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let Some(bucket) = valid
        .then(|| u16::from_str_radix(&prefix, 16).ok())
        .flatten()
    else {
        return error(
            StatusCode::BAD_REQUEST,
            "prefix must be 4 lowercase hex characters",
        );
    };
    let published = state.handle.current().await;
    bytes_response(
        "application/json",
        Bytes::from(published.range.response(bucket)),
        "public, max-age=3600",
    )
}

const FILE_CHUNK: usize = 256 * 1024;

async fn snapshot(State(state): State<AppState>) -> Response {
    let published = state.handle.current().await;
    let path = match &published.sealed {
        Sealed::Bytes(bytes) => {
            return bytes_response(
                "application/octet-stream",
                bytes.clone(),
                "public, max-age=3600",
            );
        }
        Sealed::File(path) => path.clone(),
    };
    let Ok(file) = tokio::fs::File::open(&path).await else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "snapshot not available");
    };
    let len = file.metadata().await.map(|m| m.len()).ok();
    let stream = futures::stream::unfold(file, |mut file| async move {
        use tokio::io::AsyncReadExt as _;
        let mut buf = vec![0u8; FILE_CHUNK];
        match file.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok(Bytes::from(buf)), file))
            }
            Err(e) => Some((Err(e), file)),
        }
    });
    let mut r = Body::from_stream(stream).into_response();
    let headers = r.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    if let Some(len) = len {
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    }
    r
}

async fn delta(State(state): State<AppState>, Path(from): Path<String>) -> Response {
    let published = state.handle.current().await;
    match published.deltas.get(&from) {
        Some(bytes) => bytes_response(
            "application/octet-stream",
            bytes.clone(),
            "public, max-age=86400",
        ),
        None => error(StatusCode::NOT_FOUND, "no delta from that snapshot"),
    }
}

#[derive(Serialize)]
struct ListsBody<'a> {
    snapshot: &'a SnapshotId,
    lists: &'a [ListMeta],
}

async fn lists(State(state): State<AppState>) -> Response {
    let published = state.handle.current().await;
    Json(ListsBody {
        snapshot: &published.snapshot,
        lists: &published.lists,
    })
    .into_response()
}

fn query_pairs(query: Option<&str>) -> impl Iterator<Item = (String, String)> + '_ {
    query
        .unwrap_or_default()
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(key), percent_decode(value))
        })
}

fn word<T: serde::de::DeserializeOwned>(name: &str, value: &str) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(value.to_string()))
        .map_err(|_| format!("unknown {name} {value:?}"))
}

fn parse_search(query: Option<&str>) -> Result<Query, String> {
    let mut q = Query::default();
    for (key, value) in query_pairs(query) {
        if value.is_empty() && key != "q" {
            continue;
        }
        match key.as_str() {
            "q" => q.text = value,
            "list" => q.list = Some(ListId::new(&value).map_err(|e| e.to_string())?),
            "category" => q.category = Some(word::<Category>("category", &value)?),
            "kind" => q.kind = Some(word::<EntityKind>("kind", &value)?),
            "country" => q.country = Some(CountryCode::new(&value).map_err(|e| e.to_string())?),
            "limit" => {
                q.limit = value
                    .parse::<usize>()
                    .map_err(|_| "limit must be a number")?
                    .min(MAX_LIMIT)
            }
            "offset" => {
                q.offset = value
                    .parse::<usize>()
                    .map_err(|_| "offset must be a number")?
                    .min(1_000_000)
            }
            other => return Err(format!("unknown query parameter {other:?}")),
        }
    }
    Ok(q)
}

fn no_catalog() -> Response {
    error(StatusCode::NOT_FOUND, "the database is not served here")
}

fn html_response(body: String) -> Response {
    let mut r = body.into_response();
    let headers = r.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
        ),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    r
}

fn html_error(status: StatusCode, message: &str) -> Response {
    let mut r = html_response(format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{0}</title></head><body><p>{0}</p><p><a href=\"/\">sanctions.page</a></p></body></html>",
        html::escape(message)
    ));
    *r.status_mut() = status;
    r
}

async fn home_page(State(state): State<AppState>) -> Response {
    let published = state.handle.current().await;
    match &published.catalog {
        Some(c) => html_response(html::home(c)),
        None => html_error(StatusCode::NOT_FOUND, "The database is not served here."),
    }
}

async fn search_page(State(state): State<AppState>, RawQuery(query): RawQuery) -> Response {
    let published = state.handle.current().await;
    let Some(catalog) = &published.catalog else {
        return html_error(StatusCode::NOT_FOUND, "The database is not served here.");
    };
    let q = match parse_search(query.as_deref()) {
        Ok(q) => q,
        Err(message) => return html_error(StatusCode::BAD_REQUEST, &message),
    };
    let results = catalog.search(&q);
    let limit = match q.limit {
        0 => sanctions_catalog::DEFAULT_LIMIT,
        n => n,
    };
    html_response(html::search(catalog, &q, &results, limit))
}

async fn entry_page(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let published = state.handle.current().await;
    let Some(catalog) = &published.catalog else {
        return html_error(StatusCode::NOT_FOUND, "The database is not served here.");
    };
    match id.parse::<EntryId>().ok().and_then(|id| catalog.get(&id)) {
        Some(e) => html_response(html::entry(&e, catalog.list(e.id.list()))),
        None => html_error(StatusCode::NOT_FOUND, "No such entry."),
    }
}

async fn lists_page(State(state): State<AppState>) -> Response {
    let published = state.handle.current().await;
    match &published.catalog {
        Some(c) => html_response(html::lists(c)),
        None => html_error(StatusCode::NOT_FOUND, "The database is not served here."),
    }
}

#[derive(Serialize)]
struct SearchBody<'a> {
    snapshot: &'a SnapshotId,
    #[serde(flatten)]
    results: sanctions_catalog::Results,
}

async fn search_json(State(state): State<AppState>, RawQuery(query): RawQuery) -> Response {
    let published = state.handle.current().await;
    let Some(catalog) = &published.catalog else {
        return no_catalog();
    };
    let q = match parse_search(query.as_deref()) {
        Ok(q) => q,
        Err(message) => return error(StatusCode::BAD_REQUEST, message),
    };
    Json(SearchBody {
        snapshot: catalog.snapshot(),
        results: catalog.search(&q),
    })
    .into_response()
}

#[derive(Serialize)]
struct EntryBody<'a> {
    snapshot: &'a SnapshotId,
    entry: &'a sanctions_core::Entry,
    list: Option<&'a ListMeta>,
}

async fn entry_json(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let published = state.handle.current().await;
    let Some(catalog) = &published.catalog else {
        return no_catalog();
    };
    match id.parse::<EntryId>().ok().and_then(|id| catalog.get(&id)) {
        Some(e) => Json(EntryBody {
            snapshot: catalog.snapshot(),
            entry: &e,
            list: catalog.list(e.id.list()),
        })
        .into_response(),
        None => error(StatusCode::NOT_FOUND, "no such entry"),
    }
}

const EXPORT_CHUNK: usize = 1_000;

fn export(
    published: Arc<Published>,
    content_type: &'static str,
    write: fn(&mut Vec<u8>, &Catalog, std::ops::Range<usize>) -> std::io::Result<()>,
) -> Response {
    if published.catalog.is_none() {
        return no_catalog();
    }
    let stream = export_chunks(published, write);
    let mut r = Body::from_stream(stream).into_response();
    let headers = r.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    r
}

fn export_chunks(
    published: Arc<Published>,
    write: fn(&mut Vec<u8>, &Catalog, std::ops::Range<usize>) -> std::io::Result<()>,
) -> impl futures::Stream<Item = std::io::Result<Bytes>> {
    futures::stream::unfold(0usize, move |at| {
        let published = published.clone();
        async move {
            let catalog = published.catalog.as_ref()?;
            let len = catalog.len();
            if at > len {
                return None;
            }
            let end = (at + EXPORT_CHUNK).min(len);
            let mut buf = Vec::with_capacity(256 * (end - at) + 128);
            let result = write(&mut buf, catalog, at..end).map(|()| Bytes::from(buf));
            let next = if end == len { end + 1 } else { end };
            Some((result, next))
        }
    })
}

fn csv_chunk(
    out: &mut Vec<u8>,
    catalog: &Catalog,
    range: std::ops::Range<usize>,
) -> std::io::Result<()> {
    let header = range.start == 0;
    sanctions_catalog::write_csv(out, catalog, range, header)
}

fn jsonl_chunk(
    out: &mut Vec<u8>,
    catalog: &Catalog,
    range: std::ops::Range<usize>,
) -> std::io::Result<()> {
    sanctions_catalog::write_jsonl(out, catalog, range)
}

async fn export_csv(State(state): State<AppState>) -> Response {
    export(
        state.handle.current().await,
        "text/csv; charset=utf-8",
        csv_chunk,
    )
}

async fn export_jsonl(State(state): State<AppState>) -> Response {
    export(
        state.handle.current().await,
        "application/x-ndjson",
        jsonl_chunk,
    )
}

#[cfg(test)]
mod tests;
