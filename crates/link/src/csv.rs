use std::io::BufRead;

use crate::LinkError;

pub(crate) const MAX_LINE: usize = 64 * 1024;

pub(crate) struct Reader<'a> {
    input: &'a mut dyn BufRead,
    line: String,
    header: Vec<String>,
    pub(crate) row: u64,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(input: &'a mut dyn BufRead) -> Result<Self, LinkError> {
        let mut r = Reader {
            input,
            line: String::new(),
            header: Vec::new(),
            row: 0,
        };
        r.header = r
            .next_fields()?
            .ok_or_else(|| LinkError::Malformed("no header".into()))?
            .into_iter()
            .map(|h| h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase())
            .collect();
        Ok(r)
    }

    pub(crate) fn column(&self, name: &str) -> Result<usize, LinkError> {
        self.header
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| LinkError::Malformed(format!("no column {name}")))
    }

    pub(crate) fn next_fields(&mut self) -> Result<Option<Vec<String>>, LinkError> {
        self.line.clear();
        loop {
            let n = self
                .input
                .read_line(&mut self.line)
                .map_err(|e| match e.kind() {
                    std::io::ErrorKind::InvalidData => LinkError::Malformed("not UTF-8".into()),
                    _ => LinkError::Read(e.kind().to_string()),
                })?;
            if self.line.len() > MAX_LINE {
                return Err(LinkError::Malformed(format!(
                    "row {} too long",
                    self.row + 1
                )));
            }
            if n == 0 {
                if self.line.is_empty() {
                    return Ok(None);
                }
                if !self.line.matches('"').count().is_multiple_of(2) {
                    return Err(LinkError::Malformed(format!(
                        "row {} has an open quote",
                        self.row + 1
                    )));
                }
                break;
            }
            if self.line.matches('"').count().is_multiple_of(2) {
                break;
            }
        }
        self.row += 1;
        Ok(Some(split(self.line.trim_end_matches(['\r', '\n']))))
    }
}

fn split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => out.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    out.push(field);
    out
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn splits_quoted_fields() {
        assert_eq!(split(r#"a,"b,c","d""e",,"#), ["a", "b,c", "d\"e", "", ""]);
    }
}
