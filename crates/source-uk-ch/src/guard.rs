use std::io::{self, BufRead, Read};

use crate::MAX_RECORD;

/// The caller's input, remembering whether reading it failed, so a read failure is told apart
/// from a broken archive once the zip and CSV layers have wrapped the error.
pub(crate) struct Input<'a> {
    inner: &'a mut dyn BufRead,
    pub(crate) failed: Option<io::ErrorKind>,
}

impl<'a> Input<'a> {
    pub(crate) fn new(inner: &'a mut dyn BufRead) -> Self {
        Input {
            inner,
            failed: None,
        }
    }
}

impl Read for Input<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf).inspect_err(|e| {
            if e.kind() != io::ErrorKind::Interrupted {
                self.failed = Some(e.kind());
            }
        })
    }
}

/// Passes the inflated CSV through while checking that no record runs longer than
/// [`MAX_RECORD`], so the CSV parser never buffers an unbounded record.
pub(crate) struct RecordGuard<R> {
    inner: R,
    position: u64,
    quoted: bool,
    length: usize,
    pub(crate) fault: Option<String>,
}

impl<R: Read> RecordGuard<R> {
    pub(crate) fn new(inner: R) -> Self {
        RecordGuard {
            inner,
            position: 0,
            quoted: false,
            length: 0,
            fault: None,
        }
    }
}

impl<R: Read> Read for RecordGuard<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        for &b in &buf[..n] {
            match b {
                b'"' => self.quoted = !self.quoted,
                b'\n' if !self.quoted => self.length = 0,
                _ => {}
            }
            self.length += 1;
            if self.length > MAX_RECORD {
                self.fault = Some(format!(
                    "at byte {}: record longer than 64 KiB",
                    self.position
                ));
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "record too long",
                ));
            }
            self.position += 1;
        }
        Ok(n)
    }
}
