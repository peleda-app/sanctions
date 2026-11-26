use std::io::{self, BufRead, Read};

/// Longest accepted JSON string, in bytes as written, escapes included.
pub(crate) const MAX_STRING: usize = 64 * 1024;

/// Passes the input through while checking that it is UTF-8 and that no string runs longer than
/// [`MAX_STRING`], so the JSON parser never buffers an unbounded token.
pub(crate) struct Guard<'a> {
    inner: &'a mut dyn BufRead,
    position: u64,
    in_string: bool,
    escaped: bool,
    length: usize,
    pending: u8,
    next: (u8, u8),
    pub(crate) fault: Option<String>,
}

impl<'a> Guard<'a> {
    pub(crate) fn new(inner: &'a mut dyn BufRead) -> Self {
        Guard {
            inner,
            position: 0,
            in_string: false,
            escaped: false,
            length: 0,
            pending: 0,
            next: (0x80, 0xBF),
            fault: None,
        }
    }

    fn step(&mut self, b: u8) -> Result<(), &'static str> {
        self.utf8(b)?;
        if self.in_string {
            if self.escaped {
                self.escaped = false;
            } else if b == b'\\' {
                self.escaped = true;
            } else if b == b'"' {
                self.in_string = false;
                return Ok(());
            }
            self.length += 1;
            if self.length > MAX_STRING {
                return Err("string longer than 64 KiB");
            }
        } else if b == b'"' {
            self.in_string = true;
            self.length = 0;
        }
        Ok(())
    }

    fn utf8(&mut self, b: u8) -> Result<(), &'static str> {
        if self.pending > 0 {
            if b < self.next.0 || b > self.next.1 {
                return Err("not UTF-8");
            }
            self.pending -= 1;
            self.next = (0x80, 0xBF);
            return Ok(());
        }
        (self.pending, self.next) = match b {
            0x00..=0x7F => return Ok(()),
            0xC2..=0xDF => (1, (0x80, 0xBF)),
            0xE0 => (2, (0xA0, 0xBF)),
            0xED => (2, (0x80, 0x9F)),
            0xE1..=0xEF => (2, (0x80, 0xBF)),
            0xF0 => (3, (0x90, 0xBF)),
            0xF1..=0xF3 => (3, (0x80, 0xBF)),
            0xF4 => (3, (0x80, 0x8F)),
            _ => return Err("not UTF-8"),
        };
        Ok(())
    }
}

impl Read for Guard<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        for &b in &buf[..n] {
            if let Err(reason) = self.step(b) {
                self.fault = Some(format!("at byte {}: {reason}", self.position));
                return Err(io::Error::new(io::ErrorKind::InvalidData, reason));
            }
            self.position += 1;
        }
        Ok(n)
    }
}
