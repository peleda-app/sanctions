use std::collections::{BTreeMap, HashMap, HashSet};

use sanctions_core::{
    Category, CountryCode, EntityKind, Entry, EntryId, Identifier, ListId, Name, NameKind,
};
use sanctions_source::{Publication, Sink, SourceError};

use crate::{CLOSED_KEEP_DAYS, MAX_COMPANIES, date};

pub(crate) const MAX_NATURES: usize = 4_096;
pub(crate) const MAX_CANCELLED: usize = 100_000;

const NOTICE_URL: &str = "https://www.bodacc.fr/pages/annonces-commerciales-detail/?q.id=id:";

/// What a judgment says about the company's proceedings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    /// Opens a proceeding; its date is the entry's `since`.
    Opening,
    /// Opens, converts or resumes a proceeding, or sells the business off.
    Open,
    /// A step inside a proceeding that does not change its course.
    Ongoing,
    /// A continuation plan (sauvegarde, redressement) is adopted or changed.
    Plan,
    /// The proceeding ends with the company in business: debts paid, proceeding ended or
    /// withdrawn.
    Closed,
    /// The liquidation is closed for insufficient assets: the company is gone.
    Gone,
    /// About a person rather than the company's proceeding: personal bankruptcy, ban from
    /// management.
    Ignored,
}

pub(crate) fn classify(famille: &str, nature: &str) -> Class {
    let f = famille.to_lowercase().replace('\u{2019}', "'");
    let n = nature.to_lowercase().replace('\u{2019}', "'");
    if n.contains("faillite personnelle") || n.contains("interdiction de gérer") {
        Class::Ignored
    } else if f.starts_with("avis de dépôt") {
        Class::Ongoing
    } else if n.contains("insuffisance d'actif") {
        Class::Gone
    } else if f.starts_with("rétractation") {
        Class::Closed
    } else if f.starts_with("jugement de clôture") {
        if n.contains("extinction du passif") || n.contains("sauvegarde") {
            Class::Closed
        } else {
            Class::Gone
        }
    } else if n.contains("mettant fin") {
        if n.contains("ouvrant") {
            Class::Open
        } else {
            Class::Closed
        }
    } else if n.contains("clôture de la procédure") {
        Class::Closed
    } else if f.starts_with("jugement d'ouverture") {
        Class::Opening
    } else if f.starts_with("jugement prononçant")
        || f.starts_with("loi de 1967")
        || n.contains("résolution du plan")
        || n.contains("reprise de la procédure")
        || n.contains("arrêtant un plan de cession")
    {
        Class::Open
    } else if n.contains("plan") && !n.contains("cession") {
        Class::Plan
    } else {
        Class::Ongoing
    }
}

/// Orders notices: judgment date, then publication date, then notice id.
type Order = (u32, u32, Box<str>);

struct Mark {
    order: Order,
    class: Class,
    nature: u16,
}

#[derive(Default)]
struct Company {
    name: Option<(Order, Box<str>, Option<Box<str>>)>,
    decisive: Option<Mark>,
    ongoing: Option<Mark>,
    opened: Option<Order>,
}

/// One legal entity named in one notice.
pub(crate) struct Mention<'a> {
    pub(crate) siren: u32,
    pub(crate) name: Option<&'a str>,
    pub(crate) sigle: Option<&'a str>,
}

/// One notice, already checked.
pub(crate) struct Notice<'a> {
    pub(crate) id: &'a str,
    pub(crate) published: u32,
    pub(crate) judged: Option<u32>,
    pub(crate) famille: &'a str,
    pub(crate) nature: &'a str,
}

/// Counts for the live report, by rule.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Tally {
    pub(crate) notices: u64,
    pub(crate) natural_persons: u64,
    pub(crate) unregistered: u64,
    pub(crate) corrections: u64,
    pub(crate) companies: u64,
    pub(crate) kept_open: u64,
    pub(crate) kept_ongoing: u64,
    pub(crate) kept_gone: u64,
    pub(crate) dropped_closed: u64,
    pub(crate) dropped_plan: u64,
    pub(crate) dropped_gone: u64,
    pub(crate) dropped_ignored: u64,
    pub(crate) dropped_cancelled: u64,
}

#[derive(Default)]
pub(crate) struct Book {
    companies: BTreeMap<u32, Company>,
    natures: Vec<Box<str>>,
    nature_index: HashMap<Box<str>, u16>,
    cancelled: HashSet<Box<str>>,
    pub(crate) published: Option<u32>,
    pub(crate) tally: Tally,
}

impl Book {
    pub(crate) fn saw(&mut self, published: u32) {
        self.tally.notices += 1;
        if self.published.is_none_or(|p| published > p) {
            self.published = Some(published);
        }
    }

    pub(crate) fn cancel(&mut self, id: String) {
        self.tally.corrections += 1;
        if self.cancelled.len() < MAX_CANCELLED {
            self.cancelled.insert(id.into());
        }
    }

    pub(crate) fn add(
        &mut self,
        notice: &Notice<'_>,
        who: &Mention<'_>,
    ) -> Result<(), SourceError> {
        let class = classify(notice.famille, notice.nature);
        let nature = self.nature(notice.nature)?;
        if !self.companies.contains_key(&who.siren) && self.companies.len() >= MAX_COMPANIES {
            return Err(SourceError::TooManyEntries(MAX_COMPANIES as u64));
        }
        let company = self.companies.entry(who.siren).or_default();
        let order: Order = (
            notice.judged.unwrap_or(notice.published),
            notice.published,
            notice.id.into(),
        );
        if let Some(name) = who.name
            && company.name.as_ref().is_none_or(|(o, ..)| order > *o)
        {
            company.name = Some((order.clone(), name.into(), who.sigle.map(Into::into)));
        }
        if class == Class::Opening
            && notice.judged.is_some()
            && company.opened.as_ref().is_none_or(|o| order > *o)
        {
            company.opened = Some(order.clone());
        }
        let slot = match class {
            Class::Ignored => return Ok(()),
            Class::Ongoing => &mut company.ongoing,
            _ => &mut company.decisive,
        };
        if slot.as_ref().is_none_or(|m| order > m.order) {
            *slot = Some(Mark {
                order,
                class,
                nature,
            });
        }
        Ok(())
    }

    fn nature(&mut self, text: &str) -> Result<u16, SourceError> {
        if let Some(&i) = self.nature_index.get(text) {
            return Ok(i);
        }
        if self.natures.len() >= MAX_NATURES {
            return Err(SourceError::Malformed(format!(
                "more than {MAX_NATURES} judgment natures"
            )));
        }
        let i = self.natures.len() as u16;
        self.natures.push(text.into());
        self.nature_index.insert(text.into(), i);
        Ok(i)
    }

    pub(crate) fn finish(
        mut self,
        list: &ListId,
        sink: &mut Sink<'_>,
    ) -> Result<(Publication, Tally), SourceError> {
        let mut publication = Publication {
            published: self.published.map(date::text),
            ..Publication::default()
        };
        let horizon = self.published.map(date::days);
        let companies = std::mem::take(&mut self.companies);
        self.tally.companies = companies.len() as u64;
        for (siren, mut company) in companies {
            let had = company.decisive.is_some() || company.ongoing.is_some();
            let cancelled = |m: &Option<Mark>| {
                m.as_ref()
                    .is_some_and(|m| self.cancelled.contains(&m.order.2))
            };
            if cancelled(&company.decisive) {
                company.decisive = None;
            }
            if cancelled(&company.ongoing) {
                company.ongoing = None;
            }
            if company
                .opened
                .as_ref()
                .is_some_and(|o| self.cancelled.contains(&o.2))
            {
                company.opened = None;
            }
            let Some(mark) = company.decisive.or(company.ongoing) else {
                if had {
                    self.tally.dropped_cancelled += 1;
                } else {
                    self.tally.dropped_ignored += 1;
                }
                continue;
            };
            match mark.class {
                Class::Opening | Class::Open => self.tally.kept_open += 1,
                Class::Ongoing => self.tally.kept_ongoing += 1,
                Class::Gone => {
                    let age = horizon.map(|h| h - date::days(mark.order.0));
                    if age.is_some_and(|a| a > CLOSED_KEEP_DAYS) {
                        self.tally.dropped_gone += 1;
                        continue;
                    }
                    self.tally.kept_gone += 1;
                }
                Class::Closed => {
                    self.tally.dropped_closed += 1;
                    continue;
                }
                Class::Plan => {
                    self.tally.dropped_plan += 1;
                    continue;
                }
                Class::Ignored => continue,
            }
            let local = format!("{siren:09}");
            let id = EntryId::new(list.clone(), &local)
                .map_err(|_| SourceError::Malformed("unusable SIREN".into()))?;
            let mut entry = Entry::new(id, Category::Insolvency, EntityKind::Organization);
            if let Some((_, name, sigle)) = &company.name {
                if let Ok(n) = Name::new(name, NameKind::Primary) {
                    entry.names.push(n);
                }
                if let Some(n) = sigle
                    .as_deref()
                    .and_then(|s| Name::new(s, NameKind::Alias).ok())
                {
                    entry.names.push(n);
                }
            }
            match Identifier::registration("fr-siren", &local) {
                Ok(i) => entry.identifiers.push(i),
                Err(_) => publication.skipped_identifiers += 1,
            }
            entry
                .countries
                .push(CountryCode::new("FR").expect("valid country"));
            entry
                .programs
                .push(self.natures[usize::from(mark.nature)].to_string());
            entry.since = company
                .opened
                .as_ref()
                .filter(|o| o.0 <= mark.order.0)
                .map(|o| date::text(o.0));
            if mark.order.2.bytes().all(|b| b.is_ascii_alphanumeric()) {
                entry.link = Some(format!("{NOTICE_URL}{}", mark.order.2));
            }
            entry.tidy();
            sink(entry)?;
            publication.entries += 1;
        }
        Ok((publication, self.tally))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes() {
        let cases = [
            (
                "Jugement d'ouverture",
                "Jugement d'ouverture de liquidation judiciaire",
                Class::Opening,
            ),
            (
                "Jugement d'ouverture",
                "Jugement d'extension de liquidation judiciaire",
                Class::Opening,
            ),
            (
                "Jugement prononçant",
                "Jugement de conversion en liquidation judiciaire",
                Class::Open,
            ),
            (
                "Extrait de jugement",
                "Jugement prononçant la résolution du plan de redressement et la liquidation judiciaire",
                Class::Open,
            ),
            (
                "Extrait de jugement",
                "Jugement de reprise de la procédure de liquidation judiciaire",
                Class::Open,
            ),
            (
                "Extrait de jugement",
                "Jugement arrêtant un plan de cession",
                Class::Open,
            ),
            (
                "Extrait de jugement",
                "Jugement modifiant le plan de cession",
                Class::Ongoing,
            ),
            (
                "Extrait de jugement",
                "Jugement de plan de redressement",
                Class::Plan,
            ),
            (
                "Extrait de jugement",
                "Jugement arrêtant le plan de sauvegarde",
                Class::Plan,
            ),
            (
                "Extrait de jugement",
                "Jugement modifiant le plan de continuation",
                Class::Plan,
            ),
            (
                "Extrait de jugement",
                "Jugement mettant fin à la procédure de redressement judiciaire",
                Class::Closed,
            ),
            (
                "Jugement prononçant",
                "Jugement mettant fin à la procédure de traitement de sortie de crise et ouvrant une procédure de liquidation judiciaire",
                Class::Open,
            ),
            (
                "Extrait de jugement",
                "Clôture de la procédure à défaut d'arrêté du plan dans le délai",
                Class::Closed,
            ),
            (
                "Jugement de clôture",
                "Jugement de clôture pour extinction du passif",
                Class::Closed,
            ),
            (
                "Jugement de clôture",
                "Jugement de clôture de la procédure de sauvegarde",
                Class::Closed,
            ),
            (
                "Jugement de clôture",
                "Jugement de clôture pour insuffisance d'actif",
                Class::Gone,
            ),
            (
                "Jugement de clôture",
                "Jugement de clôture pour insuffisance d\u{2019}actif",
                Class::Gone,
            ),
            (
                "Jugement de clôture",
                "Autre jugement de clôture",
                Class::Gone,
            ),
            (
                "Loi de 1967",
                "Jugement de clôture de la liquidation des biens pour insuffisance d'actif",
                Class::Gone,
            ),
            (
                "Loi de 1967",
                "Autre jugement de liquidation des biens",
                Class::Open,
            ),
            (
                "Rétractation sur tierce opposition",
                "Rétractation de jugement d'ouverture sur tierce opposition",
                Class::Closed,
            ),
            (
                "Avis de dépôt",
                "Dépôt de l'état des créances",
                Class::Ongoing,
            ),
            (
                "Avis de dépôt",
                "Dépôt du projet de répartition",
                Class::Ongoing,
            ),
            (
                "Extrait de jugement",
                "Autre jugement et ordonnance",
                Class::Ongoing,
            ),
            (
                "Arrêt de la Cour d'Appel",
                "Autre arrêt de la Cour d'Appel",
                Class::Ongoing,
            ),
            (
                "Extrait de jugement",
                "Jugement de faillite personnelle",
                Class::Ignored,
            ),
            (
                "Extrait de jugement",
                "Jugement d'interdiction de gérer",
                Class::Ignored,
            ),
        ];
        for (famille, nature, class) in cases {
            assert_eq!(classify(famille, nature), class, "{nature}");
        }
    }
}
