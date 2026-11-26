//! Lists, entries, identifiers, keys, policy and verdicts shared by every Sanctions module.
//!
//! Everything here is plain data: no I/O and no network. Identifier normalization and keys must
//! give the same bytes on every client and server, so they are part of the public contract, and
//! so is the serialized form of [`Verdict`].

mod entry;
mod error;
mod identifier;
mod key;
mod list;
mod register;
mod verdict;

pub use entry::{
    CountryCode, EntityKind, Entry, EntryId, LinkedIdentifier, MAX_LOCAL_ID_LEN, MAX_NAME_LEN,
    Name, NameKind,
};
pub use error::CoreError;
pub use identifier::{Identifier, IdentifierKind, SHARED_HOSTS, is_shared_host};
pub use key::{BUCKETS, Key};
pub use list::{Category, ListId, MAX_LIST_ID_LEN};
pub use register::{Register, registration_in, russian_number};
pub use verdict::{
    Action, Direction, Hit, Location, MatchKind, Policy, PolicyRule, Strength, Verdict,
};
