#![no_main]

use std::{collections::HashMap, sync::Arc, sync::LazyLock};

use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    http::{Method, Request, StatusCode},
};
use libfuzzer_sys::fuzz_target;
use sanctions_catalog::Catalog;
use sanctions_core::Policy;
use sanctions_engine::Engine;
use sanctions_index::testing::fixture;
use sanctions_index_memory::MemoryIndex;
use sanctions_server::{Published, Sealed, ServerConfig, router};
use tokio::runtime::Runtime;
use tower::ServiceExt;

const ROUTES: [(&str, bool); 10] = [
    ("/v1/check?", true),
    ("/v1/search?", false),
    ("/search?", false),
    ("/entry/", false),
    ("/v1/entries/", false),
    ("/v1/range/", false),
    ("/v1/delta/", false),
    ("/v1/lists?", false),
    ("/?", false),
    ("/", true),
];

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
});

static APP: LazyLock<Router> = LazyLock::new(|| {
    let snapshot = fixture();
    let mut deltas = HashMap::new();
    deltas.insert("abc".to_string(), Bytes::from_static(b"delta"));
    let published = Published {
        snapshot: snapshot.id(),
        lists: snapshot.lists.clone(),
        sealed: Sealed::Bytes(Bytes::from(snapshot.seal(None))),
        deltas,
        range: Arc::new(snapshot.range()),
        engine: Some(Engine::new(
            Arc::new(MemoryIndex::new(&snapshot)),
            Policy::default(),
        )),
        catalog: Some(Arc::new(Catalog::new(snapshot))),
    };
    router(
        published,
        ServerConfig {
            token: None,
            max_message: 1 << 16,
        },
    )
    .0
});

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    let (prefix, post) = ROUTES[usize::from(pick) % ROUTES.len()];
    let (tail, body) = match rest.iter().position(|&b| b == 0) {
        Some(at) => (&rest[..at], &rest[at + 1..]),
        None => (rest, &[][..]),
    };
    let Ok(tail) = std::str::from_utf8(tail) else {
        return;
    };
    let method = if post { Method::POST } else { Method::GET };
    let Ok(request) = Request::builder()
        .method(method)
        .uri(format!("{prefix}{tail}"))
        .body(Body::from(body.to_vec()))
    else {
        return;
    };
    RUNTIME.block_on(async {
        let response = APP.clone().oneshot(request).await.expect("infallible");
        let status = response.status();
        assert_ne!(status, StatusCode::INTERNAL_SERVER_ERROR);
        let _ = to_bytes(response.into_body(), 1 << 24).await;
    });
});
