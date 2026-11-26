use std::{
    io::{self, Write},
    ops::Range,
};

use crate::Catalog;

/// The header row of [`write_csv`].
pub const CSV_HEADER: &str =
    "id,list,category,kind,name,aliases,identifiers,linked,countries,programs,since,link";

/// Writes the entries at the positions in `range` as JSON lines: one entry object per line, in
/// the snapshot's form, copied without decoding.
pub fn write_jsonl(out: &mut dyn Write, catalog: &Catalog, range: Range<usize>) -> io::Result<()> {
    for json in catalog.json_range(range) {
        out.write_all(json)?;
        out.write_all(b"\n")?;
    }
    Ok(())
}

fn field(s: &str) -> String {
    let s = s.replace(['\r', '\n'], " ");
    if s.contains([',', '"']) || s.starts_with(['=', '+', '-', '@']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

fn joined<I: IntoIterator<Item = String>>(items: I) -> String {
    items.into_iter().collect::<Vec<_>>().join(" | ")
}

/// Writes the entries at the positions in `range` as CSV, after [`CSV_HEADER`] when `header` is
/// set: one row per entry, several values in one cell separated by ` | `, identifiers written
/// `kind:value`, linked identifiers followed by their source in parentheses.
pub fn write_csv(
    out: &mut dyn Write,
    catalog: &Catalog,
    range: Range<usize>,
    header: bool,
) -> io::Result<()> {
    if header {
        writeln!(out, "{CSV_HEADER}")?;
    }
    for at in range {
        let e = &catalog.entry_at(at);
        let primary = e.primary_name().map(|n| n.text().to_string());
        let row = [
            e.id.to_string(),
            e.id.list().to_string(),
            json_word(&e.category),
            json_word(&e.kind),
            primary.clone().unwrap_or_default(),
            joined(
                e.names
                    .iter()
                    .map(|n| n.text().to_string())
                    .filter(|n| Some(n) != primary.as_ref()),
            ),
            joined(e.identifiers.iter().map(ToString::to_string)),
            joined(
                e.linked
                    .iter()
                    .map(|l| format!("{} ({})", l.identifier, l.via)),
            ),
            joined(e.countries.iter().map(ToString::to_string)),
            joined(e.programs.iter().cloned()),
            e.since.clone().unwrap_or_default(),
            e.link.clone().unwrap_or_default(),
        ];
        let row: Vec<String> = row.iter().map(|f| field(f)).collect();
        writeln!(out, "{}", row.join(","))?;
    }
    Ok(())
}

fn json_word<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}
