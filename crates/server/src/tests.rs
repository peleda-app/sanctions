use std::{collections::HashMap, sync::Arc};

use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    http::{Request, StatusCode, header},
};
use sanctions_catalog::Catalog;
use sanctions_core::{Identifier, Key, Policy};
use sanctions_engine::Engine;
use sanctions_index::testing::fixture;
use sanctions_index_memory::MemoryIndex;
use sanctions_snapshot::{RANGE_RESPONSE_BLOCK, RangeBucket, SecretKey, Snapshot};
use tower::ServiceExt;

use crate::{Published, Sealed, ServerConfig, percent_decode, router};

fn published(engine: bool) -> Published {
    let snapshot = fixture();
    let key = SecretKey::from_seed([1; 32]);
    let mut deltas = HashMap::new();
    deltas.insert("abc".to_string(), Bytes::from_static(b"delta"));
    Published {
        snapshot: snapshot.id(),
        lists: snapshot.lists.clone(),
        sealed: Sealed::Bytes(Bytes::from(snapshot.seal(Some(&key)))),
        deltas,
        range: Arc::new(snapshot.range()),
        engine: engine
            .then(|| Engine::new(Arc::new(MemoryIndex::new(&snapshot)), Policy::default())),
        catalog: Some(Arc::new(Catalog::new(snapshot.clone()))),
    }
}

fn app(token: Option<&str>) -> Router {
    router(
        published(true),
        ServerConfig {
            token: token.map(str::to_string),
            ..ServerConfig::default()
        },
    )
    .0
}

async fn send(app: Router, req: Request<Body>) -> (StatusCode, Bytes) {
    let r = app.oneshot(req).await.unwrap();
    let status = r.status();
    (status, to_bytes(r.into_body(), usize::MAX).await.unwrap())
}

fn post(uri: &str, body: &'static str) -> Request<Body> {
    Request::post(uri).body(Body::from(body)).unwrap()
}

#[tokio::test]
async fn check_holds_outbound_mail_to_listed_address() {
    let (status, body) = send(
        app(None),
        post(
            "/v1/check?direction=out&from=me%40example.com&rcpt=sales%40example.org",
            "From: me@example.com\r\n\r\nHi\r\n",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["action"], "hold");
    assert_eq!(json["hits"][0]["location"], "envelope_to");
}

#[tokio::test]
async fn check_validates_query_and_token() {
    for uri in [
        "/v1/check",
        "/v1/check?direction=sideways",
        "/v1/check?direction=in&x=1",
    ] {
        let (status, _) = send(app(None), post(uri, "")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
    }
    let (status, _) = send(app(Some("secret")), post("/v1/check?direction=in", "")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let req = Request::post("/v1/check?direction=in")
        .header(header::AUTHORIZATION, "Bearer secret")
        .body(Body::from(""))
        .unwrap();
    let (status, _) = send(app(Some("secret")), req).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        router(published(false), ServerConfig::default()).0,
        post("/v1/check?direction=in", ""),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn range_buckets_are_public_and_padded() {
    let key = Key::of(&Identifier::email("sales@example.org").unwrap());
    let get = |uri: String| Request::get(uri).body(Body::empty()).unwrap();
    let (status, body) = send(
        app(Some("secret")),
        get(format!("/v1/range/{}", key.prefix())),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.len() % RANGE_RESPONSE_BLOCK, 0);
    let bucket: RangeBucket = serde_json::from_slice(&body).unwrap();
    assert!(bucket.records.iter().any(|r| r.key == key));
    for bad in ["ABCD", "abc", "abcde", "zzzz"] {
        let (status, _) = send(app(None), get(format!("/v1/range/{bad}"))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
}

#[tokio::test]
async fn snapshot_delta_lists_health() {
    let get = |uri: &str| Request::get(uri).body(Body::empty()).unwrap();
    let (status, body) = send(app(None), get("/v1/snapshot")).await;
    assert_eq!(status, StatusCode::OK);
    let key = SecretKey::from_seed([1; 32]).public();
    assert_eq!(Snapshot::open(&body, Some(&key)).unwrap(), fixture());
    let (status, body) = send(app(None), get("/v1/delta/abc")).await;
    assert_eq!((status, &body[..]), (StatusCode::OK, &b"delta"[..]));
    let (status, _) = send(app(None), get("/v1/delta/zzz")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = send(app(None), get("/v1/lists")).await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["snapshot"], fixture().id().as_str());
    assert_eq!(json["lists"][0]["list"], "example-list");
    let (status, body) = send(app(None), get("/health")).await;
    assert_eq!((status, &body[..]), (StatusCode::OK, &b"ok"[..]));
}

#[tokio::test]
async fn replacing_the_publication() {
    let (app, handle) = router(published(false), ServerConfig::default());
    handle.replace(published(true)).await;
    let (status, _) = send(app, post("/v1/check?direction=in", "")).await;
    assert_eq!(status, StatusCode::OK);
}

#[test]
fn percent_decoding() {
    assert_eq!(percent_decode("a%40b.example"), "a@b.example");
    assert_eq!(percent_decode("a+b"), "a b");
    assert_eq!(percent_decode("bad%zz%4"), "bad%zz%4");
    assert_eq!(percent_decode("%D0%BF"), "п");
    assert_eq!(percent_decode("п%"), "п%");
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn search_api_and_pages() {
    let snapshot = fixture();
    let first = &snapshot.entries[0];
    let name = first.primary_name().unwrap().text().to_string();
    let q = name.replace(' ', "+");
    let (status, body) = send(app(None), get(&format!("/v1/search?q={q}&limit=5"))).await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["results"][0]["entry"]["id"], first.id.to_string());
    assert_eq!(json["snapshot"], snapshot.id().as_str());

    for uri in [
        "/v1/search?nope=1",
        "/v1/search?category=war",
        "/v1/search?limit=x",
    ] {
        let (status, _) = send(app(None), get(uri)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
    }

    let id = first.id.to_string();
    let (status, body) = send(app(None), get(&format!("/v1/entries/{id}"))).await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["entry"]["id"], id);
    assert_eq!(json["list"]["list"], first.id.list().as_str());
    let (status, _) = send(app(None), get("/v1/entries/us-ofac-sdn:nope")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    for uri in [
        "/",
        "/lists",
        "/api",
        &format!("/search?q={q}"),
        &format!("/entry/{id}"),
    ] {
        let r = app(None).oneshot(get(uri)).await.unwrap();
        assert_eq!(r.status(), StatusCode::OK, "{uri}");
        assert!(
            r.headers()[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .starts_with("default-src 'none'")
        );
        let body = to_bytes(r.into_body(), usize::MAX).await.unwrap();
        assert!(
            std::str::from_utf8(&body)
                .unwrap()
                .starts_with("<!doctype html>")
        );
    }
    let (_, body) = send(app(None), get(&format!("/search?q={q}"))).await;
    assert!(
        std::str::from_utf8(&body)
            .unwrap()
            .contains(&format!("/entry/{id}"))
    );
    let (status, _) = send(app(None), get("/entry/none:1")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn pages_escape_queries() {
    let (_, body) = send(
        app(None),
        get("/search?q=%3Cscript%3Ealert(1)%3C%2Fscript%3E"),
    )
    .await;
    let html = std::str::from_utf8(&body).unwrap();
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
}

#[tokio::test]
async fn exports_stream_every_entry() {
    let n = fixture().entries.len();
    let (status, body) = send(app(None), get("/v1/export.jsonl")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(std::str::from_utf8(&body).unwrap().lines().count(), n);
    let (status, body) = send(app(None), get("/v1/export.csv")).await;
    assert_eq!(status, StatusCode::OK);
    let csv = std::str::from_utf8(&body).unwrap();
    assert!(csv.starts_with(sanctions_catalog::CSV_HEADER));
    assert_eq!(csv.lines().count(), n + 1);
}

#[tokio::test]
async fn database_routes_need_a_catalog() {
    let mut p = published(false);
    p.catalog = None;
    let app = router(p, ServerConfig::default()).0;
    for uri in ["/", "/v1/search?q=x", "/v1/export.csv"] {
        let (status, _) = send(app.clone(), get(uri)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
    }
}
