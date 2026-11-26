use std::{collections::BTreeSet, fmt};

use sanctions_core::{Entry, EntryId, ListId};
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::{FORMAT, ListMeta, SnapshotError, SnapshotId, seal};

/// What a snapshot holds besides its entries, as [`crate::Snapshot::open_each`] returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotHead {
    /// The id of the body as sealed.
    pub id: SnapshotId,
    /// When it was built, Unix seconds.
    pub created: u64,
    /// The lists, sorted by id.
    pub lists: Vec<ListMeta>,
}

pub(crate) fn open_each(
    bytes: &[u8],
    trusted: Option<&seal::PublicKey>,
    each: &mut dyn FnMut(Entry),
) -> Result<SnapshotHead, SnapshotError> {
    let body = seal::unseal("snapshot", bytes, trusted)?;
    let mut stream = Stream {
        each,
        format: None,
        created: None,
        lists: None,
    };
    let mut de = serde_json::Deserializer::from_slice(body);
    (&mut stream)
        .deserialize(&mut de)
        .and_then(|()| de.end())
        .map_err(|e| SnapshotError::Malformed(format!("body: {e}")))?;
    if stream.format != Some(FORMAT) {
        return Err(SnapshotError::Malformed(format!(
            "format {:?} is not {FORMAT}",
            stream.format
        )));
    }
    let mut lists = stream
        .lists
        .ok_or_else(|| SnapshotError::Malformed("no lists".into()))?;
    lists.sort_by(|a, b| a.list.cmp(&b.list));
    lists.dedup_by(|a, b| a.list == b.list);
    Ok(SnapshotHead {
        id: SnapshotId::of(body),
        created: stream
            .created
            .ok_or_else(|| SnapshotError::Malformed("no created".into()))?,
        lists,
    })
}

struct Stream<'f> {
    each: &'f mut dyn FnMut(Entry),
    format: Option<u32>,
    created: Option<u64>,
    lists: Option<Vec<ListMeta>>,
}

impl<'de> DeserializeSeed<'de> for &mut Stream<'_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for &mut Stream<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a snapshot body")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<(), M::Error> {
        while let Some(key) = map.next_key::<std::borrow::Cow<'de, str>>()? {
            match key.as_ref() {
                "format" => {
                    let format: u32 = map.next_value()?;
                    if format != FORMAT {
                        return Err(de::Error::custom(format!(
                            "format {format} is not {FORMAT}"
                        )));
                    }
                    self.format = Some(format);
                }
                "created" => self.created = Some(map.next_value()?),
                "lists" => self.lists = Some(map.next_value()?),
                "entries" => map.next_value_seed(Entries(&mut *self))?,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }
}

struct Entries<'a, 'f>(&'a mut Stream<'f>);

impl<'de> DeserializeSeed<'de> for Entries<'_, '_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Entries<'_, '_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("entries sorted by id")
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<(), S::Error> {
        let known: BTreeSet<ListId> = self
            .0
            .lists
            .as_ref()
            .ok_or_else(|| de::Error::custom("lists must come before entries"))?
            .iter()
            .map(|l| l.list.clone())
            .collect();
        let mut last: Option<EntryId> = None;
        while let Some(mut e) = seq.next_element::<Entry>()? {
            if !known.contains(e.id.list()) {
                return Err(de::Error::custom(format!(
                    "entry {} has no list metadata",
                    e.id
                )));
            }
            if last.as_ref().is_some_and(|l| l >= &e.id) {
                return Err(de::Error::custom(format!("entry {} out of order", e.id)));
            }
            e.tidy();
            last = Some(e.id.clone());
            (self.0.each)(e);
        }
        Ok(())
    }
}
