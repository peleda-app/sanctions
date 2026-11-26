use std::{collections::HashSet, io::BufRead};

use sanctions_core::ListId;
use sanctions_source::{Publication, Sink, SourceError};

use crate::{
    MAX_ENTRIES,
    html::{self, Handler, attr},
    row::{self, clean},
};

/// Longest paragraph kept, in bytes; the rest is dropped.
const MAX_TEXT: usize = 8 * 1024;
const MAX_PARAGRAPHS: usize = 256;
const MAX_CELLS: usize = 16;
const MAX_TABLE_DEPTH: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Before,
    Annex,
    After,
}

#[derive(Default)]
struct Text {
    bytes: Vec<u8>,
    cut: bool,
}

impl Text {
    fn push(&mut self, bytes: &[u8]) {
        if self.bytes.len() + bytes.len() <= MAX_TEXT {
            self.bytes.extend_from_slice(bytes);
        } else {
            self.cut = true;
        }
    }

    fn take(&mut self) -> Result<String, SourceError> {
        let bytes = std::mem::take(&mut self.bytes);
        let cut = std::mem::take(&mut self.cut);
        match String::from_utf8(bytes) {
            Ok(s) => Ok(s),
            Err(e) if cut && e.utf8_error().error_len().is_none() => {
                let valid = e.utf8_error().valid_up_to();
                let mut bytes = e.into_bytes();
                bytes.truncate(valid);
                Ok(String::from_utf8(bytes).unwrap_or_default())
            }
            Err(_) => Err(SourceError::Malformed("text is not UTF-8".into())),
        }
    }
}

struct Parser<'a, 's> {
    list: &'a ListId,
    sink: &'a mut Sink<'s>,
    publication: Publication,
    phase: Phase,
    html_closed: bool,
    title: Option<Text>,
    depth: usize,
    row: Option<Vec<Vec<String>>>,
    cell: Option<Vec<String>>,
    paragraph: Text,
    rows: u64,
    seen: HashSet<u32>,
}

pub(crate) fn parse(
    list: &ListId,
    minimum: u64,
    input: &mut dyn BufRead,
    sink: &mut Sink<'_>,
) -> Result<Publication, SourceError> {
    let mut parser = Parser {
        list,
        sink,
        publication: Publication::default(),
        phase: Phase::Before,
        html_closed: false,
        title: None,
        depth: 0,
        row: None,
        cell: None,
        paragraph: Text::default(),
        rows: 0,
        seen: HashSet::new(),
    };
    html::run(input, &mut parser)?;
    if parser.phase == Phase::Before {
        return Err(SourceError::Malformed("Annex IV not found".into()));
    }
    if !parser.html_closed {
        return Err(SourceError::Malformed("cut short before </html>".into()));
    }
    if parser.phase == Phase::Annex {
        parser.finish_row()?;
    }
    if parser.rows == 0 {
        return Err(SourceError::Malformed("Annex IV has no table rows".into()));
    }
    if parser.publication.entries < minimum {
        return Err(SourceError::Malformed(format!(
            "Annex IV yields {} entries, fewer than {minimum}",
            parser.publication.entries
        )));
    }
    Ok(parser.publication)
}

fn has_class(attrs: &str, class: &str) -> bool {
    attr(attrs, "class").is_some_and(|c| c.split_whitespace().any(|c| c == class))
}

impl Handler for Parser<'_, '_> {
    fn start(&mut self, name: &str, attrs: &str) -> Result<(), SourceError> {
        match name {
            "meta" if self.publication.published.is_none() => {
                if attr(attrs, "property") == Some("eli:date_document") {
                    self.publication.published = attr(attrs, "content").and_then(iso_date);
                }
            }
            "p" if has_class(attrs, "title-annex-1") => {
                self.flush_paragraph()?;
                self.title = Some(Text::default());
            }
            "p" | "br" | "div" | "li" => self.flush_paragraph()?,
            _ => {}
        }
        if self.phase != Phase::Annex {
            return Ok(());
        }
        match name {
            "table" => {
                if self.depth >= MAX_TABLE_DEPTH {
                    return Err(SourceError::Malformed("tables nested too deep".into()));
                }
                self.depth += 1;
            }
            "tr" if self.depth == 1 => {
                self.finish_row()?;
                self.row = Some(Vec::new());
            }
            "td" | "th" if self.depth == 1 && self.row.is_some() => {
                self.finish_cell()?;
                self.cell = Some(Vec::new());
            }
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self, name: &str) -> Result<(), SourceError> {
        match name {
            "html" => self.html_closed = true,
            "p" if self.title.is_some() => {
                let title = clean(&self.title.take().unwrap_or_default().take()?);
                self.title_seen(&title)?;
            }
            "p" | "div" | "li" => self.flush_paragraph()?,
            _ => {}
        }
        if self.phase != Phase::Annex {
            return Ok(());
        }
        match name {
            "td" | "th" if self.depth == 1 => self.finish_cell()?,
            "tr" if self.depth == 1 => self.finish_row()?,
            "table" if self.depth > 0 => {
                if self.depth == 1 {
                    self.finish_row()?;
                }
                self.depth -= 1;
            }
            _ => {}
        }
        Ok(())
    }

    fn text(&mut self, bytes: &[u8]) {
        if let Some(title) = self.title.as_mut() {
            title.push(bytes);
        } else if self.cell.is_some() {
            self.paragraph.push(bytes);
        }
    }
}

impl Parser<'_, '_> {
    fn title_seen(&mut self, title: &str) -> Result<(), SourceError> {
        if !title.starts_with("ANNEX ") {
            return Ok(());
        }
        match (title == "ANNEX IV", self.phase) {
            (true, Phase::Before) => self.phase = Phase::Annex,
            (true, _) => return Err(SourceError::Malformed("Annex IV appears twice".into())),
            (false, Phase::Annex) => {
                self.finish_row()?;
                self.depth = 0;
                self.phase = Phase::After;
            }
            (false, _) => {}
        }
        Ok(())
    }

    fn flush_paragraph(&mut self) -> Result<(), SourceError> {
        let Some(cell) = self.cell.as_mut() else {
            return Ok(());
        };
        let text = clean(&self.paragraph.take()?);
        if !text.is_empty() && cell.len() < MAX_PARAGRAPHS {
            cell.push(text);
        }
        Ok(())
    }

    fn finish_cell(&mut self) -> Result<(), SourceError> {
        self.flush_paragraph()?;
        if let (Some(cell), Some(row)) = (self.cell.take(), self.row.as_mut())
            && row.len() < MAX_CELLS
        {
            row.push(cell);
        }
        Ok(())
    }

    fn finish_row(&mut self) -> Result<(), SourceError> {
        self.finish_cell()?;
        let Some(cells) = self.row.take() else {
            return Ok(());
        };
        let Some(first) = cells.first().map(|c| c.join(" ")) else {
            return Ok(());
        };
        let Some(number) = row::number(&first) else {
            if cells.len() >= 3 && !first.eq_ignore_ascii_case("number") {
                self.publication.skipped_records += 1;
            }
            return Ok(());
        };
        self.rows += 1;
        if self.rows > 2 * MAX_ENTRIES {
            return Err(SourceError::TooManyEntries(MAX_ENTRIES));
        }
        if !self.seen.insert(number) {
            self.publication.skipped_records += 1;
            return Ok(());
        }
        let Some(mut entry) = row::entry(self.list, number, &cells, &mut self.publication) else {
            self.publication.skipped_records += 1;
            return Ok(());
        };
        if self.publication.entries >= MAX_ENTRIES {
            return Err(SourceError::TooManyEntries(MAX_ENTRIES));
        }
        entry.tidy();
        (self.sink)(entry)?;
        self.publication.entries += 1;
        Ok(())
    }
}

fn iso_date(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let shape = b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        });
    shape.then(|| text.to_string())
}
