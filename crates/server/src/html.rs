use std::fmt::Write as _;

use sanctions_catalog::{Catalog, Found, Matched, Query, Results};
use sanctions_core::{Category, EntityKind, Entry};
use sanctions_snapshot::ListMeta;

const STYLE: &str = "body{font:16px/1.5 system-ui,sans-serif;max-width:60rem;margin:0 auto;padding:1rem;color:#1b1b1b;background:#fff}\
a{color:#0b57d0}header{display:flex;gap:1rem;align-items:center;flex-wrap:wrap;margin-bottom:1.5rem}\
header a.home{font-weight:700;font-size:1.2rem;text-decoration:none;color:inherit}\
form.search{display:flex;gap:.5rem;flex-wrap:wrap;flex:1}form.search input[name=q]{flex:1;min-width:14rem}\
input,select,button{font:inherit;padding:.35rem .5rem}table{border-collapse:collapse;width:100%}\
th,td{text-align:left;vertical-align:top;padding:.35rem .5rem;border-bottom:1px solid #ddd}\
.tag{display:inline-block;padding:0 .4rem;border-radius:.3rem;font-size:.85rem;background:#eee}\
.sanction{background:#fde2e1}.export_control{background:#fff0c2}.debarment{background:#e4e9ff}.insolvency{background:#e3f2e5}\
.muted{color:#666;font-size:.9rem}ol.results{padding-left:1.2rem}ol.results li{margin-bottom:.8rem}\
footer{margin-top:2rem;color:#666;font-size:.85rem}@media(prefers-color-scheme:dark){body{background:#111;color:#e6e6e6}\
a{color:#8ab4f8}th,td{border-color:#333}.tag{background:#333}.sanction{background:#5c2420}\
.export_control{background:#4d3d0a}.debarment{background:#262f5c}.insolvency{background:#1e3d24}.muted,footer{color:#9a9a9a}}";

pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~:".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn word<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn category_label(c: Category) -> &'static str {
    match c {
        Category::Sanction => "Sanctions",
        Category::ExportControl => "Export control",
        Category::Debarment => "Debarment",
        Category::Insolvency => "Insolvency",
    }
}

fn tag(c: Category) -> String {
    format!(
        "<span class=\"tag {}\">{}</span>",
        word(&c),
        category_label(c)
    )
}

fn page(title: &str, q: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>{title}</title><style>{STYLE}</style></head><body>\
<header><a class=\"home\" href=\"/\">sanctions.page</a>\
<form class=\"search\" action=\"/search\" method=\"get\" role=\"search\">\
<input type=\"search\" name=\"q\" value=\"{q}\" placeholder=\"Name, company number, LEI, domain, email, BIC, IMO\" aria-label=\"Search\">\
<button>Search</button></form></header><main>{body}</main>\
<footer>An open database of official sanctions, export control and caution lists, rebuilt from the publishers' files. \
Not legal advice: check the publisher's notice before acting. <a href=\"/lists\">Sources and licences</a> · \
<a href=\"/api\">API and downloads</a></footer></body></html>",
        title = escape(title),
        q = escape(q),
    )
}

pub(crate) fn home(catalog: &Catalog) -> String {
    let mut body = String::from(
        "<h1>Search sanctions, export control and insolvency lists</h1>\
<p>Look up people, companies, vessels and aircraft on the lists of the United States, the European Union, \
the United Kingdom, Canada and the United Nations, and companies in insolvency proceedings in the United Kingdom \
and France. Search by name, or by any identifier: company or tax number, LEI, website, email address, BIC, \
IMO number or digital currency address.</p><table><tr><th>Category</th><th>Entries</th></tr>",
    );
    for (c, n) in catalog.count_by_category() {
        let _ = write!(
            body,
            "<tr><td><a href=\"/search?category={}\">{}</a></td><td>{n}</td></tr>",
            word(&c),
            tag(c)
        );
    }
    body.push_str("</table>");
    let _ = write!(
        body,
        "<p class=\"muted\">{} lists, snapshot <code>{}</code>.</p>",
        catalog.lists().len(),
        &catalog.snapshot().as_str()[..12]
    );
    page("sanctions.page", "", &body)
}

fn selector<T: serde::Serialize + Copy + PartialEq>(
    name: &str,
    label: &str,
    options: &[(T, &str)],
    current: Option<T>,
) -> String {
    let mut s = format!(
        "<select name=\"{name}\" aria-label=\"{label}\"><option value=\"\">Any {label}</option>"
    );
    for (v, text) in options {
        let _ = write!(
            s,
            "<option value=\"{}\"{}>{}</option>",
            word(v),
            if current == Some(*v) { " selected" } else { "" },
            text
        );
    }
    s.push_str("</select>");
    s
}

fn query_string(q: &Query, offset: usize) -> String {
    let mut parts = vec![format!("q={}", encode(&q.text))];
    if let Some(l) = &q.list {
        parts.push(format!("list={l}"));
    }
    if let Some(c) = q.category {
        parts.push(format!("category={}", word(&c)));
    }
    if let Some(k) = q.kind {
        parts.push(format!("kind={}", word(&k)));
    }
    if let Some(c) = q.country {
        parts.push(format!("country={c}"));
    }
    if offset > 0 {
        parts.push(format!("offset={offset}"));
    }
    parts.join("&")
}

fn summary(e: &Entry) -> String {
    let mut bits = vec![word(&e.kind), e.id.list().to_string()];
    if !e.countries.is_empty() {
        bits.push(
            e.countries
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    if let Some(p) = e.programs.first() {
        bits.push(p.clone());
    }
    if let Some(s) = &e.since {
        bits.push(format!("since {s}"));
    }
    escape(&bits.join(" · "))
}

fn matched(f: &Found) -> String {
    match &f.matched {
        Matched::Identifier { identifier, linked } => format!(
            "matched {}{}",
            escape(&identifier.to_string()),
            if *linked { " (linked)" } else { "" }
        ),
        Matched::Name { name, score } => {
            format!("matched name “{}”, score {score:.2}", escape(name))
        }
        Matched::Filter => String::new(),
    }
}

pub(crate) fn search(catalog: &Catalog, q: &Query, r: &Results, limit: usize) -> String {
    let mut body = String::from("<form class=\"search\" action=\"/search\" method=\"get\">");
    let _ = write!(
        body,
        "<input type=\"hidden\" name=\"q\" value=\"{}\">",
        escape(&q.text)
    );
    body.push_str(&selector(
        "category",
        "category",
        &[
            (Category::Sanction, "Sanctions"),
            (Category::ExportControl, "Export control"),
            (Category::Debarment, "Debarment"),
            (Category::Insolvency, "Insolvency"),
        ],
        q.category,
    ));
    body.push_str(&selector(
        "kind",
        "kind",
        &[
            (EntityKind::Person, "Person"),
            (EntityKind::Organization, "Organization"),
            (EntityKind::Vessel, "Vessel"),
            (EntityKind::Aircraft, "Aircraft"),
        ],
        q.kind,
    ));
    body.push_str("<select name=\"list\" aria-label=\"list\"><option value=\"\">Any list</option>");
    for l in catalog.lists() {
        let _ = write!(
            body,
            "<option value=\"{id}\"{sel}>{id}</option>",
            id = l.list,
            sel = if q.list.as_ref() == Some(&l.list) {
                " selected"
            } else {
                ""
            }
        );
    }
    body.push_str("</select><button>Filter</button></form>");
    let _ = write!(
        body,
        "<p class=\"muted\">{} result{}.</p><ol class=\"results\" start=\"{}\">",
        r.total,
        if r.total == 1 { "" } else { "s" },
        q.offset + 1
    );
    for f in &r.results {
        let e = &f.entry;
        let name = e.primary_name().map(|n| n.text()).unwrap_or("(no name)");
        let _ = write!(
            body,
            "<li><a href=\"/entry/{}\">{}</a> {}<br><span class=\"muted\">{}</span><br><span class=\"muted\">{}</span></li>",
            encode(&e.id.to_string()),
            escape(name),
            tag(e.category),
            summary(e),
            matched(f)
        );
    }
    body.push_str("</ol><p>");
    if q.offset > 0 {
        let _ = write!(
            body,
            "<a href=\"/search?{}\">Previous</a> ",
            query_string(q, q.offset.saturating_sub(limit))
        );
    }
    if q.offset + limit < r.total {
        let _ = write!(
            body,
            "<a href=\"/search?{}\">Next</a>",
            query_string(q, q.offset + limit)
        );
    }
    body.push_str("</p>");
    let title = if q.text.is_empty() {
        "Browse".to_string()
    } else {
        format!("{} · search", q.text)
    };
    page(&title, &q.text, &body)
}

pub(crate) fn entry(e: &Entry, list: Option<&ListMeta>) -> String {
    let name = e.primary_name().map(|n| n.text()).unwrap_or("(no name)");
    let mut body = format!(
        "<h1>{}</h1><p>{} {}</p><table>",
        escape(name),
        tag(e.category),
        summary(e)
    );
    let mut row = |k: &str, v: String| {
        if !v.is_empty() {
            let _ = write!(body, "<tr><th>{k}</th><td>{v}</td></tr>");
        }
    };
    row(
        "Entry",
        format!("<code>{}</code>", escape(&e.id.to_string())),
    );
    row("Kind", escape(&word(&e.kind)));
    row(
        "Names",
        e.names
            .iter()
            .map(|n| {
                format!(
                    "{} <span class=\"muted\">{}</span>",
                    escape(n.text()),
                    word(&n.kind())
                )
            })
            .collect::<Vec<_>>()
            .join("<br>"),
    );
    row(
        "Identifiers",
        e.identifiers
            .iter()
            .map(|i| format!("<code>{}</code>", escape(&i.to_string())))
            .collect::<Vec<_>>()
            .join("<br>"),
    );
    row(
        "Linked",
        e.linked
            .iter()
            .map(|l| {
                let via = match l.via.strip_prefix("wikidata:") {
                    Some(q) => format!(
                        "<a href=\"https://www.wikidata.org/wiki/{}\">Wikidata {}</a>",
                        encode(q),
                        escape(q)
                    ),
                    None => escape(&l.via),
                };
                format!(
                    "<code>{}</code> <span class=\"muted\">via {via}, not published by the list</span>",
                    escape(&l.identifier.to_string())
                )
            })
            .collect::<Vec<_>>()
            .join("<br>"),
    );
    row(
        "Countries",
        escape(
            &e.countries
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        ),
    );
    row(
        if e.category == Category::Insolvency {
            "Proceedings"
        } else {
            "Programmes"
        },
        e.programs
            .iter()
            .map(|p| escape(p))
            .collect::<Vec<_>>()
            .join("<br>"),
    );
    row("Since", e.since.as_deref().map(escape).unwrap_or_default());
    row(
        "Publisher's page",
        e.link
            .as_deref()
            .filter(|l| l.starts_with("https://") || l.starts_with("http://"))
            .map(|l| {
                format!(
                    "<a href=\"{0}\" rel=\"nofollow noopener\">{0}</a>",
                    escape(l)
                )
            })
            .unwrap_or_default(),
    );
    if let Some(l) = list {
        row(
            "List",
            format!(
                "{} — {}<br><span class=\"muted\">published {}, {}</span><br><a href=\"{}\" rel=\"nofollow noopener\">source file</a>",
                escape(&l.publisher),
                escape(&l.title),
                escape(l.published.as_deref().unwrap_or("date not stated")),
                escape(&l.license),
                escape(&l.url)
            ),
        );
    }
    body.push_str("</table>");
    let _ = write!(
        body,
        "<p class=\"muted\"><a href=\"/v1/entries/{}\">JSON</a></p>",
        encode(&e.id.to_string())
    );
    page(name, "", &body)
}

pub(crate) fn lists(catalog: &Catalog) -> String {
    let mut body = String::from(
        "<h1>Sources and licences</h1><p>Every entry comes from an official publication, downloaded from its \
publisher and rebuilt into this database without editorial changes. Websites and LEIs marked as linked come \
from GLEIF and Wikidata (both CC0), never from the lists themselves.</p>\
<table><tr><th>List</th><th>Publisher and title</th><th>Category</th><th>Entries</th><th>Published</th><th>Licence</th></tr>",
    );
    for l in catalog.lists() {
        let _ = write!(
            body,
            "<tr><td><a href=\"/search?list={id}\">{id}</a></td><td>{}<br><span class=\"muted\">{}</span><br><a href=\"{}\" rel=\"nofollow noopener\">source</a></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            escape(&l.publisher),
            escape(&l.title),
            escape(&l.url),
            tag(l.category),
            l.entries,
            escape(l.published.as_deref().unwrap_or("—")),
            escape(&l.license),
            id = l.list,
        );
    }
    body.push_str("</table>");
    page("Sources and licences", "", &body)
}

pub(crate) fn api() -> String {
    page(
        "API and downloads",
        "",
        "<h1>API and downloads</h1><table>\
<tr><th>Request</th><th>Answer</th></tr>\
<tr><td><code>GET /v1/search?q=…</code></td><td>Results as JSON. Filters: <code>list</code>, <code>category</code>, <code>kind</code>, <code>country</code>; paging: <code>limit</code> (up to 100), <code>offset</code>.</td></tr>\
<tr><td><code>GET /v1/entries/{id}</code></td><td>One entry and its list's provenance as JSON.</td></tr>\
<tr><td><code>GET /v1/lists</code></td><td>The lists, their publishers, dates and licences.</td></tr>\
<tr><td><a href=\"/v1/export.csv\"><code>GET /v1/export.csv</code></a></td><td>Every entry as CSV, one row per entry.</td></tr>\
<tr><td><a href=\"/v1/export.jsonl\"><code>GET /v1/export.jsonl</code></a></td><td>Every entry as JSON lines.</td></tr>\
<tr><td><code>GET /v1/snapshot</code>, <code>/v1/delta/{from}</code></td><td>The signed snapshot and deltas, for screening offline.</td></tr>\
<tr><td><code>GET /v1/range/{4 hex}</code></td><td>A k-anonymity range bucket: screen an address or a domain without sending it.</td></tr>\
</table><p>Searches sent to <code>/search</code> and <code>/v1/search</code> travel in the clear to this server. They are not logged, \
but to screen private correspondence use the range API or the snapshot, which never reveal what is looked up.</p>",
    )
}
