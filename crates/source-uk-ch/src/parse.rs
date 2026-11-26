use std::{
    collections::HashSet,
    io::{self, Read},
};

use csv::StringRecord;
use sanctions_core::{
    Category, CountryCode, EntityKind, Entry, EntryId, Identifier, ListId, Name, NameKind,
};
use sanctions_source::{Publication, Sink, SourceError};

use crate::{
    MAX_ENTRIES,
    guard::{Input, RecordGuard},
};

const SCHEME: &str = "gb-crn";
const PAGE: &str = "https://find-and-update.company-information.service.gov.uk/company/";
const MAX_PREVIOUS: usize = 100;
const EOCD: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const EOCD_LEN: usize = 22;
const TAIL: usize = EOCD_LEN + u16::MAX as usize;

/// Words of a `CompanyStatus` that name insolvency proceedings.
const PROCEEDINGS: [&str; 4] = [
    "liquidation",
    "administration",
    "receiver",
    "voluntary arrangement",
];

enum Fault {
    Source(SourceError),
    Broken(String),
}

impl From<SourceError> for Fault {
    fn from(e: SourceError) -> Self {
        Fault::Source(e)
    }
}

struct Columns {
    name: usize,
    number: usize,
    status: usize,
    countries: Vec<usize>,
    previous: Vec<usize>,
}

impl Columns {
    fn new(headers: &StringRecord) -> Result<Self, SourceError> {
        let find = |name: &str| headers.iter().position(|h| h.trim() == name);
        let (Some(name), Some(number), Some(status)) = (
            find("CompanyName"),
            find("CompanyNumber"),
            find("CompanyStatus"),
        ) else {
            return Err(SourceError::Malformed(
                "header: not a Free Company Data Product".into(),
            ));
        };
        let countries = ["RegAddress.Country", "CountryOfOrigin"]
            .into_iter()
            .filter_map(find)
            .collect();
        let mut previous: Vec<(u32, usize)> = headers
            .iter()
            .enumerate()
            .filter_map(|(i, h)| {
                let n = h
                    .trim()
                    .strip_prefix("PreviousName_")?
                    .strip_suffix(".CompanyName")?;
                Some((n.parse().ok()?, i))
            })
            .take(MAX_PREVIOUS)
            .collect();
        previous.sort_unstable();
        Ok(Columns {
            name,
            number,
            status,
            countries,
            previous: previous.into_iter().map(|(_, i)| i).collect(),
        })
    }
}

struct Parser<'a, 's> {
    list: &'a ListId,
    sink: &'a mut Sink<'s>,
    publication: Publication,
    seen: HashSet<String>,
}

pub(crate) fn parse(
    list: &ListId,
    input: &mut dyn io::BufRead,
    sink: &mut Sink<'_>,
) -> Result<Publication, SourceError> {
    let mut input = Input::new(input);
    let mut parser = Parser {
        list,
        sink,
        publication: Publication::default(),
        seen: HashSet::new(),
    };
    let result = parser
        .archive(&mut input)
        .and_then(|()| trailer(&mut input));
    match result {
        Ok(()) => Ok(parser.publication),
        Err(Fault::Source(e)) => Err(e),
        Err(Fault::Broken(reason)) => Err(match input.failed {
            Some(kind) => SourceError::Read(kind.to_string()),
            None => SourceError::Malformed(reason),
        }),
    }
}

fn broken(e: &io::Error) -> Fault {
    if e.kind() == io::ErrorKind::UnexpectedEof {
        Fault::Broken("cut short".into())
    } else {
        Fault::Broken(format!("archive: {e}"))
    }
}

fn zip_fault(e: zip::result::ZipError) -> Fault {
    match e {
        zip::result::ZipError::Io(e) => broken(&e),
        e => Fault::Broken(format!("not a supported zip archive: {e}")),
    }
}

/// Reads the rest of the archive after its CSV entry and checks that it ends with a whole end of
/// central directory record, so an archive cut after its data is not taken as complete.
fn trailer(input: &mut Input<'_>) -> Result<(), Fault> {
    let mut tail = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = match input.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(broken(&e)),
        };
        tail.extend_from_slice(&buf[..n]);
        if tail.len() > 2 * TAIL {
            tail.drain(..tail.len() - TAIL);
        }
    }
    let whole = (0..=tail.len().saturating_sub(EOCD_LEN)).rev().any(|p| {
        tail.len() >= p + EOCD_LEN
            && tail[p..p + 4] == EOCD
            && p + EOCD_LEN + usize::from(u16::from_le_bytes([tail[p + 20], tail[p + 21]]))
                == tail.len()
    });
    if whole {
        Ok(())
    } else {
        Err(Fault::Broken(
            "cut short: no end of central directory".into(),
        ))
    }
}

/// `YYYY-MM-DD` from a file name ending in `-YYYY-MM-DD.csv`.
fn file_date(name: &str) -> Option<String> {
    let stem = name.get(..name.len().checked_sub(4)?)?;
    let d = stem.get(stem.len().checked_sub(10)?..)?;
    let b = d.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    if b[4] != b'-' || b[7] != b'-' || !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return None;
    }
    let (m, day): (u32, u32) = (d[5..7].parse().ok()?, d[8..10].parse().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&day)).then(|| d.to_string())
}

fn insolvent(status: &str) -> bool {
    let lower = status.to_ascii_lowercase();
    PROCEEDINGS.iter().any(|p| lower.contains(p))
}

/// The United Kingdom and its nations, and the few other countries spelled out plainly enough
/// to map; ambiguous groupings such as `CHANNEL ISLANDS` and stray values are dropped.
fn country(raw: &str) -> Option<CountryCode> {
    let code = match raw.trim().to_ascii_lowercase().as_str() {
        "united kingdom" | "great britain" | "england" | "wales" | "scotland"
        | "northern ireland" | "england and wales" | "uk" => "GB",
        "ireland" | "republic of ireland" => "IE",
        "united states" | "usa" | "united states of america" => "US",
        "isle of man" => "IM",
        "jersey" => "JE",
        "guernsey" => "GG",
        "gibraltar" => "GI",
        "virgin islands, british" | "british virgin islands" => "VG",
        "bermuda" => "BM",
        "germany" => "DE",
        "france" => "FR",
        "netherlands" => "NL",
        "luxembourg" => "LU",
        "switzerland" => "CH",
        "italy" => "IT",
        "spain" => "ES",
        "greece" => "GR",
        "sweden" => "SE",
        "panama" => "PA",
        "india" => "IN",
        "brazil" => "BR",
        "morocco" => "MA",
        "new zealand" => "NZ",
        "australia" => "AU",
        "canada" => "CA",
        "marshall islands" => "MH",
        _ => return None,
    };
    CountryCode::new(code).ok()
}

impl Parser<'_, '_> {
    fn archive(&mut self, input: &mut Input<'_>) -> Result<(), Fault> {
        let mut file = match zip::read::read_zipfile_from_stream(input) {
            Ok(Some(file)) => file,
            Ok(None) => return Err(Fault::Broken("archive holds no file".into())),
            Err(e) => return Err(zip_fault(e)),
        };
        let name = file.name().map_err(zip_fault)?.into_owned();
        if !name.to_ascii_lowercase().ends_with(".csv") {
            return Err(Fault::Source(SourceError::Malformed(
                "first archive entry is not a CSV file".into(),
            )));
        }
        self.publication.published = file_date(&name);
        let mut guard = RecordGuard::new(&mut file);
        let result = self.records(&mut guard);
        match (result, guard.fault.take()) {
            (Err(Fault::Broken(_)), Some(fault)) => {
                Err(Fault::Source(SourceError::Malformed(fault)))
            }
            (result, _) => result,
        }
    }

    fn records<R: Read>(&mut self, input: R) -> Result<(), Fault> {
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .has_headers(true)
            .from_reader(input);
        let columns = Columns::new(reader.headers().map_err(csv_fault)?)?;
        let mut record = StringRecord::new();
        while reader.read_record(&mut record).map_err(csv_fault)? {
            self.take(&columns, &record)?;
        }
        Ok(())
    }

    fn take(&mut self, c: &Columns, r: &StringRecord) -> Result<(), SourceError> {
        let field = |i: usize| r.get(i).map_or("", str::trim);
        let status = field(c.status);
        if !insolvent(status) {
            return Ok(());
        }
        let Some((registration, id)) = Identifier::registration(SCHEME, field(c.number))
            .ok()
            .and_then(|reg| {
                let local = reg.value().strip_prefix("gb-crn:")?.to_string();
                let id = EntryId::new(self.list.clone(), &local).ok()?;
                Some((reg, id))
            })
        else {
            self.publication.skipped_records += 1;
            return Ok(());
        };
        if !self.seen.insert(id.local().to_string()) {
            self.publication.skipped_records += 1;
            return Ok(());
        }
        if self.publication.entries >= MAX_ENTRIES {
            return Err(SourceError::TooManyEntries(MAX_ENTRIES));
        }
        let mut entry = Entry::new(id, Category::Insolvency, EntityKind::Organization);
        if let Ok(n) = Name::new(field(c.name), NameKind::Primary) {
            entry.names.push(n);
        }
        for &i in &c.previous {
            if let Ok(n) = Name::new(field(i), NameKind::Alias) {
                entry.names.push(n);
            }
        }
        entry.link = Some(format!("{PAGE}{}", entry.id.local()));
        entry.identifiers.push(registration);
        entry.countries = c
            .countries
            .iter()
            .filter_map(|&i| country(field(i)))
            .collect();
        entry.programs.push(status.to_string());
        entry.tidy();
        (self.sink)(entry)?;
        self.publication.entries += 1;
        Ok(())
    }
}

fn csv_fault(e: csv::Error) -> Fault {
    let line = e.position().map(csv::Position::line);
    match e.into_kind() {
        csv::ErrorKind::Io(e) => broken(&e),
        csv::ErrorKind::Utf8 { pos, .. } => Fault::Source(SourceError::Malformed(format!(
            "line {}: not UTF-8",
            pos.map_or(0, |p| p.line())
        ))),
        _ => Fault::Source(SourceError::Malformed(format!(
            "line {}: not CSV",
            line.unwrap_or(0)
        ))),
    }
}
