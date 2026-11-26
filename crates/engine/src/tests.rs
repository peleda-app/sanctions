use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use sanctions_core::{Action, Direction, Identifier, Location, MatchKind, Policy, Strength};
use sanctions_extract::Envelope;
use sanctions_index::{Index, IndexError, KeyMatch, NameMatch, testing::fixture};
use sanctions_index_memory::MemoryIndex;

use crate::{Engine, EngineError, expand};

fn engine() -> Engine {
    Engine::new(Arc::new(MemoryIndex::new(&fixture())), Policy::default())
}

fn envelope(to: &str) -> Envelope {
    Envelope {
        mail_from: Some("me@example.com".into()),
        rcpt_to: vec![to.into()],
    }
}

#[tokio::test]
async fn outbound_exact_hit_holds() {
    let msg = b"From: me@example.com\r\nTo: Sales <SALES@example.org>\r\n\r\nHello\r\n";
    let r = engine()
        .check(Direction::Outbound, &envelope("sales@example.org"), msg)
        .await
        .unwrap();
    assert_eq!(r.verdict.action, Action::Hold);
    let seen: Vec<(String, Location)> = r
        .verdict
        .hits
        .iter()
        .map(|h| (h.entry.to_string(), h.location))
        .collect();
    assert!(seen.contains(&("example-list:1".into(), Location::EnvelopeTo)));
    assert!(seen.contains(&("example-list:2".into(), Location::To)));
    assert!(r.verdict.hits.iter().all(|h| h.strength == Strength::Exact));
}

#[tokio::test]
async fn inbound_tags_and_subdomains_match() {
    let msg = b"From: x@mail.example-trading.example\r\n\r\nSee https://shop.example-trading.example/a\r\n";
    let r = engine()
        .check(Direction::Inbound, &Envelope::default(), msg)
        .await
        .unwrap();
    assert_eq!(r.verdict.action, Action::Tag);
    assert!(
        r.verdict
            .hits
            .iter()
            .any(|h| h.matched == MatchKind::Domain && h.location == Location::From)
    );
    assert!(r.verdict.hits.iter().any(|h| h.location == Location::Body));
}

#[tokio::test]
async fn names_match_exactly_and_approximately() {
    let msg = "From: \"TRADING EXAMPLE COMPANY LTD\" <a@example.net>\r\n\
               To: \"Muhammad Example Al-Khalidi\" <b@example.net>\r\n\r\nHi\r\n";
    let r = engine()
        .check(Direction::Outbound, &Envelope::default(), msg.as_bytes())
        .await
        .unwrap();
    assert!(r.approximate_names);
    assert_eq!(r.verdict.action, Action::Tag);
    let exact = r
        .verdict
        .hits
        .iter()
        .find(|h| h.entry.to_string() == "example-list:1" && h.location == Location::From)
        .unwrap();
    assert_eq!(exact.strength, Strength::Exact);
    assert_eq!(exact.matched, MatchKind::Name);
    let approx = r
        .verdict
        .hits
        .iter()
        .find(|h| h.entry.to_string() == "example-list:2")
        .unwrap();
    assert!(matches!(approx.strength, Strength::Approximate { similarity } if similarity >= 0.9));
}

#[tokio::test]
async fn clean_mail_passes() {
    let msg = b"From: a@example.com\r\nTo: b@example.net\r\n\r\nNothing here\r\n";
    let r = engine()
        .check(Direction::Outbound, &envelope("b@example.net"), msg)
        .await
        .unwrap();
    assert_eq!(r.verdict.action, Action::Pass);
    assert!(r.verdict.hits.is_empty());
    assert!(r.screened > 0);
    let json = serde_json::to_value(&r).unwrap();
    assert_eq!(json["action"], "pass");
    assert_eq!(json["direction"], "outbound");
}

struct Slow;

#[async_trait]
impl Index for Slow {
    async fn lookup(&self, _: &[sanctions_core::Key]) -> Result<Vec<KeyMatch>, IndexError> {
        tokio::time::sleep(Duration::from_secs(60)).await;
        Ok(Vec::new())
    }
    async fn search_names(&self, _: &[String], _: f32) -> Result<Vec<NameMatch>, IndexError> {
        Ok(Vec::new())
    }
    fn ranks_names(&self) -> bool {
        false
    }
}

#[tokio::test(start_paused = true)]
async fn deadline_is_an_error() {
    let e = Engine::new(Arc::new(Slow), Policy::default()).with_deadline(Duration::from_secs(1));
    let r = e
        .check(Direction::Outbound, &envelope("a@example.org"), b"")
        .await;
    assert_eq!(r, Err(EngineError::Index(IndexError::Timeout)));
}

#[test]
fn expansion() {
    let d = Identifier::domain("a.b.example.co.uk").unwrap();
    let got: Vec<String> = expand(&d).iter().map(|i| i.value().to_string()).collect();
    assert_eq!(
        got,
        [
            "a.b.example.co.uk",
            "b.example.co.uk",
            "example.co.uk",
            "co.uk"
        ]
    );
    let b = Identifier::bic("EXAMPL2A123").unwrap();
    assert_eq!(expand(&b).len(), 2);
    let e = Identifier::email("a@b.example").unwrap();
    assert_eq!(expand(&e).len(), 1);
}
