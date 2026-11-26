//! An index over the hosted range API: the client sends only the 4 hex characters of each key's
//! bucket and compares full keys itself, so the service never learns which address, domain,
//! wallet or name was screened.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use sanctions_core::Key;
use sanctions_index::{Index, IndexError, KeyMatch, MAX_KEYS_PER_LOOKUP, NameMatch};
use sanctions_snapshot::{RangeBucket, RangeRecord};
use tokio::sync::Mutex;

/// Largest range response accepted, in bytes.
pub const MAX_RESPONSE: usize = 1 << 20;

/// Settings of a remote index.
#[derive(Debug, Clone)]
pub struct RemoteConfig {
    /// Base URL of the service, such as `https://sanctions.page`.
    pub base_url: String,
    /// Deadline of one bucket request.
    pub timeout: Duration,
    /// How long a fetched bucket is reused.
    pub cache_ttl: Duration,
    /// Most buckets kept in the cache.
    pub cache_cap: usize,
}

impl RemoteConfig {
    /// Defaults for a base URL: 5 s per request, buckets kept for an hour, at most 4096 buckets
    /// (about 16 MB) cached.
    pub fn new(base_url: impl Into<String>) -> Self {
        RemoteConfig {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            timeout: Duration::from_secs(5),
            cache_ttl: Duration::from_secs(3600),
            cache_cap: 4096,
        }
    }
}

type Records = Arc<Vec<RangeRecord>>;

/// The remote index. Safe to share; buckets of one lookup are fetched concurrently.
///
/// Exact keys only: approximate names need the whole list, so [`Index::search_names`] returns
/// nothing and exact name keys go through [`Index::lookup`] like any other key.
pub struct RemoteIndex {
    client: reqwest::Client,
    config: RemoteConfig,
    cache: Mutex<HashMap<u16, (Instant, Records)>>,
}

impl RemoteIndex {
    /// A remote index with its own HTTP client.
    pub fn new(config: RemoteConfig) -> Result<Self, IndexError> {
        let client = reqwest::Client::builder()
            .timeout(config.timeout)
            .user_agent(concat!("sanctions/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| IndexError::Unavailable("cannot build HTTP client".into()))?;
        Ok(RemoteIndex {
            client,
            config,
            cache: Mutex::new(HashMap::new()),
        })
    }

    async fn cached(&self, bucket: u16) -> Option<Records> {
        let cache = self.cache.lock().await;
        cache
            .get(&bucket)
            .filter(|(at, _)| at.elapsed() < self.config.cache_ttl)
            .map(|(_, r)| r.clone())
    }

    async fn store(&self, bucket: u16, records: Records) {
        let mut cache = self.cache.lock().await;
        if cache.len() >= self.config.cache_cap && !cache.contains_key(&bucket) {
            let oldest = cache.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| *k);
            if let Some(k) = oldest {
                cache.remove(&k);
            }
        }
        if self.config.cache_cap > 0 {
            cache.insert(bucket, (Instant::now(), records));
        }
    }

    async fn bucket(&self, bucket: u16) -> Result<Records, IndexError> {
        if let Some(r) = self.cached(bucket).await {
            return Ok(r);
        }
        let prefix = format!("{bucket:04x}");
        let url = format!("{}/v1/range/{prefix}", self.config.base_url);
        let response = self.client.get(url).send().await.map_err(map_error)?;
        if !response.status().is_success() {
            return Err(IndexError::Unavailable(format!(
                "status {}",
                response.status().as_u16()
            )));
        }
        if response
            .content_length()
            .is_some_and(|l| l as usize > MAX_RESPONSE)
        {
            return Err(IndexError::Invalid("response too large".into()));
        }
        let body = response.bytes().await.map_err(map_error)?;
        if body.len() > MAX_RESPONSE {
            return Err(IndexError::Invalid("response too large".into()));
        }
        let parsed: RangeBucket = serde_json::from_slice(&body)
            .map_err(|_| IndexError::Invalid("bucket does not parse".into()))?;
        if parsed.prefix != prefix || parsed.records.iter().any(|r| r.key.bucket() != bucket) {
            return Err(IndexError::Invalid("bucket of another prefix".into()));
        }
        let records = Arc::new(parsed.records);
        self.store(bucket, records.clone()).await;
        Ok(records)
    }
}

fn map_error(e: reqwest::Error) -> IndexError {
    if e.is_timeout() {
        IndexError::Timeout
    } else {
        IndexError::Unavailable("request failed".into())
    }
}

#[async_trait]
impl Index for RemoteIndex {
    async fn lookup(&self, keys: &[Key]) -> Result<Vec<KeyMatch>, IndexError> {
        if keys.len() > MAX_KEYS_PER_LOOKUP {
            return Err(IndexError::TooMany);
        }
        let mut by_bucket: BTreeMap<u16, HashSet<Key>> = BTreeMap::new();
        for k in keys {
            by_bucket.entry(k.bucket()).or_default().insert(*k);
        }
        let fetched = futures::future::try_join_all(
            by_bucket
                .keys()
                .map(|b| async move { Ok::<_, IndexError>((*b, self.bucket(*b).await?)) }),
        )
        .await?;
        let mut out = Vec::new();
        for (bucket, records) in fetched {
            let wanted = &by_bucket[&bucket];
            for r in records.iter().filter(|r| wanted.contains(&r.key)) {
                out.push(KeyMatch {
                    key: r.key,
                    hits: r.hits.clone(),
                });
            }
        }
        Ok(out)
    }

    async fn search_names(&self, _: &[String], _: f32) -> Result<Vec<NameMatch>, IndexError> {
        Ok(Vec::new())
    }

    fn ranks_names(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests;
