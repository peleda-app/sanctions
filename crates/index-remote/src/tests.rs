use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{Router, body::Bytes, extract::Request, middleware::Next, routing::get};
use sanctions_core::{Identifier, Key};
use sanctions_index::{
    Index, IndexError,
    testing::{conformance, fixture},
};
use sanctions_server::{Published, ServerConfig, router};

use crate::{RemoteConfig, RemoteIndex};

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

fn published() -> Published {
    let s = fixture();
    Published {
        snapshot: s.id(),
        lists: s.lists.clone(),
        sealed: sanctions_server::Sealed::Bytes(Bytes::from(s.seal(None))),
        deltas: HashMap::new(),
        range: Arc::new(s.range()),
        engine: None,
        catalog: None,
    }
}

async fn counted() -> (String, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    let app = router(published(), ServerConfig::default())
        .0
        .layer(axum::middleware::from_fn(
            move |req: Request, next: Next| {
                let counter = counter.clone();
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    next.run(req).await
                }
            },
        ));
    (serve(app).await, hits)
}

#[tokio::test]
async fn conforms() {
    let (url, _) = counted().await;
    conformance(&RemoteIndex::new(RemoteConfig::new(url)).unwrap(), false).await;
}

#[tokio::test]
async fn caches_buckets_and_sends_only_prefixes() {
    let (url, requests) = counted().await;
    let index = RemoteIndex::new(RemoteConfig::new(format!("{url}/"))).unwrap();
    let key = Key::of(&Identifier::email("sales@example.org").unwrap());
    assert_eq!(index.lookup(&[key, key]).await.unwrap().len(), 1);
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    index.lookup(&[key]).await.unwrap();
    assert_eq!(requests.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn refuses_foreign_buckets_and_errors() {
    let wrong = Router::new().route(
        "/v1/range/{prefix}",
        get(|| async { r#"{"prefix":"0000","snapshot":"x","records":[]}"# }),
    );
    let url = serve(wrong).await;
    let index = RemoteIndex::new(RemoteConfig::new(url)).unwrap();
    let mut key_bytes = [0u8; 32];
    key_bytes[0] = 0xab;
    let key = Key::from_bytes(key_bytes);
    assert!(matches!(
        index.lookup(&[key]).await,
        Err(IndexError::Invalid(_))
    ));

    let broken = Router::new().route(
        "/v1/range/{prefix}",
        get(|| async { (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "no") }),
    );
    let index = RemoteIndex::new(RemoteConfig::new(serve(broken).await)).unwrap();
    assert!(matches!(
        index.lookup(&[key]).await,
        Err(IndexError::Unavailable(_))
    ));

    let slow = Router::new().route(
        "/v1/range/{prefix}",
        get(|| async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            "late"
        }),
    );
    let mut config = RemoteConfig::new(serve(slow).await);
    config.timeout = Duration::from_millis(100);
    let index = RemoteIndex::new(config).unwrap();
    assert_eq!(index.lookup(&[key]).await, Err(IndexError::Timeout));
}
