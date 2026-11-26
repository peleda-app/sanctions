use std::{fmt, io::BufRead};

use sanctions_core::ListId;
use sanctions_source::{Publication, Sink, SourceError};
use serde::{
    Deserialize, Deserializer,
    de::{self, DeserializeSeed, SeqAccess, Visitor},
};

use crate::{
    date,
    guard::Guard,
    rules::{Book, Mention, Notice, Tally},
};

const MAX_PERSONS: usize = 100;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Record {
    id: Option<String>,
    dateparution: Option<String>,
    typeavis: Option<String>,
    listepersonnes: Option<String>,
    jugement: Option<String>,
    parutionavisprecedent: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Persons {
    personne: OneOrMany<Person>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Person {
    type_personne: Option<String>,
    numero_immatriculation: Option<Registration>,
    #[serde(rename = "inscriptionRM")]
    inscription_rm: Option<CraftRegistration>,
    denomination: Option<String>,
    sigle: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Registration {
    numero_identification: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CraftRegistration {
    #[serde(rename = "numeroIdentificationRM")]
    number: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Judgment {
    #[serde(rename = "type")]
    kind: Option<String>,
    famille: Option<String>,
    nature: Option<String>,
    date: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Previous {
    nom_publication: Option<String>,
    numero_parution: Option<String>,
    numero_annonce: Option<String>,
}

/// One object or a list of up to [`MAX_PERSONS`] of them; `null` is empty.
struct OneOrMany<T>(Vec<T>);

impl<T> Default for OneOrMany<T> {
    fn default() -> Self {
        OneOrMany(Vec::new())
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for OneOrMany<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = OneOrMany<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object, a list of objects or null")
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(OneOrMany(Vec::new()))
            }

            fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(de::value::MapAccessDeserializer::new(map))
                    .map(|one| OneOrMany(vec![one]))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some(item) = seq.next_element::<Option<T>>()? {
                    if let Some(item) = item
                        && out.len() < MAX_PERSONS
                    {
                        out.push(item);
                    }
                }
                Ok(OneOrMany(out))
            }
        }
        d.deserialize_any(V(std::marker::PhantomData))
    }
}

struct Parser {
    book: Book,
    skipped: u64,
    stop: Option<SourceError>,
}

pub(crate) fn parse(
    list: &ListId,
    input: &mut dyn BufRead,
    sink: &mut Sink<'_>,
) -> Result<(Publication, Tally), SourceError> {
    let mut guard = Guard::new(input);
    let mut parser = Parser {
        book: Book::default(),
        skipped: 0,
        stop: None,
    };
    let result = {
        let mut de = serde_json::Deserializer::from_reader(&mut guard);
        Notices(&mut parser)
            .deserialize(&mut de)
            .and_then(|()| de.end())
    };
    if let Err(e) = result {
        return Err(parser
            .stop
            .take()
            .or_else(|| guard.fault.take().map(SourceError::Malformed))
            .unwrap_or_else(|| classify(&e)));
    }
    let skipped = parser.skipped;
    parser
        .book
        .finish(list, sink)
        .map(|(mut publication, tally)| {
            publication.skipped_records += skipped;
            (publication, tally)
        })
}

fn classify(e: &serde_json::Error) -> SourceError {
    use serde_json::error::Category as C;
    let at = format!("line {} column {}", e.line(), e.column());
    match e.classify() {
        C::Io => SourceError::Read(
            e.io_error_kind()
                .map_or_else(|| "unknown".into(), |k| k.to_string()),
        ),
        C::Eof => SourceError::Malformed(format!("cut short at {at}")),
        C::Syntax => SourceError::Malformed(e.to_string()),
        C::Data => SourceError::Malformed(format!("{at}: not a BODACC export")),
    }
}

struct Notices<'p>(&'p mut Parser);

impl<'de> DeserializeSeed<'de> for Notices<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Notices<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of BODACC notices")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while let Some(record) = seq.next_element::<Record>()? {
            if let Err(e) = self.0.take(record) {
                self.0.stop = Some(e);
                return Err(de::Error::custom("stopped"));
            }
        }
        Ok(())
    }
}

fn notice_id(text: &str) -> bool {
    !text.is_empty() && text.len() <= 32 && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The id of the notice a correction or cancellation refers to: the bulletin letter, the issue
/// number and the notice number.
fn previous_id(raw: &str) -> Option<String> {
    let p: Previous = serde_json::from_str(raw).ok()?;
    let letter = p
        .nom_publication
        .as_deref()
        .and_then(|n| n.trim().chars().last())
        .filter(char::is_ascii_uppercase)
        .unwrap_or('A');
    let digits = |s: Option<String>| {
        s.map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    };
    let id = format!(
        "{letter}{}{}",
        digits(p.numero_parution)?,
        digits(p.numero_annonce)?
    );
    notice_id(&id).then_some(id)
}

/// A SIREN from a registration number as written: 9 digits once spaces are removed, or the
/// first 9 of a 14-digit SIRET.
fn siren(raw: &str) -> Option<u32> {
    let digits: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match digits.len() {
        9 => digits.parse().ok(),
        14 => digits[..9].parse().ok(),
        _ => None,
    }
}

impl Parser {
    fn take(&mut self, r: Record) -> Result<(), SourceError> {
        let (Some(id), Some(published)) = (
            r.id.as_deref().map(str::trim).filter(|id| notice_id(id)),
            r.dateparution.as_deref().and_then(date::compact),
        ) else {
            self.skipped += 1;
            return Ok(());
        };
        self.book.saw(published);
        let judgment: Option<Judgment> = r
            .jugement
            .as_deref()
            .and_then(|j| serde_json::from_str(j).ok());
        let kind = r.typeavis.as_deref().map(str::trim).unwrap_or_default();
        let cancels = kind == "annulation"
            || judgment
                .as_ref()
                .and_then(|j| j.kind.as_deref())
                .is_some_and(|k| k.trim() == "annule");
        if cancels || kind == "rectificatif" {
            if let Some(previous) = r.parutionavisprecedent.as_deref().and_then(previous_id) {
                self.book.cancel(previous);
            }
            if cancels {
                return Ok(());
            }
        }
        let persons: Option<Persons> = r
            .listepersonnes
            .as_deref()
            .and_then(|p| serde_json::from_str(p).ok());
        let (Some(judgment), Some(persons)) = (judgment, persons) else {
            self.skipped += 1;
            return Ok(());
        };
        let Some(nature) = judgment
            .nature
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        else {
            self.skipped += 1;
            return Ok(());
        };
        let notice = Notice {
            id,
            published,
            judged: judgment.date.as_deref().and_then(date::compact),
            famille: judgment.famille.as_deref().unwrap_or_default().trim(),
            nature,
        };
        let mut usable = false;
        let mut unregistered = false;
        for person in &persons.personne.0 {
            match person.type_personne.as_deref().map(str::trim) {
                Some("pm") => {}
                Some("pp") => {
                    self.book.tally.natural_persons += 1;
                    usable = true;
                    continue;
                }
                _ => continue,
            }
            let number = person
                .numero_immatriculation
                .as_ref()
                .and_then(|n| n.numero_identification.as_deref())
                .or_else(|| person.inscription_rm.as_ref()?.number.as_deref());
            let Some(siren) = number.and_then(siren) else {
                self.book.tally.unregistered += 1;
                unregistered = true;
                continue;
            };
            usable = true;
            self.book.add(
                &notice,
                &Mention {
                    siren,
                    name: person.denomination.as_deref(),
                    sigle: person.sigle.as_deref(),
                },
            )?;
        }
        if unregistered || !usable {
            self.skipped += 1;
        }
        Ok(())
    }
}
