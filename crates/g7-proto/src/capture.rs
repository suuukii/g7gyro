//! Capture files: raw telemetry payloads with their arrival times.
//!
//! Layout: an 8-byte magic, then records of a u64 LE microsecond timestamp and
//! the 60-byte payload. Payloads hold controller input only, no serial numbers.

use crate::telemetry::PAYLOAD_LEN;
use std::io::{self, Read, Write};

const MAGIC: &[u8; 8] = b"G7CAP\x00\x01\x00";

pub struct Writer<W: Write>(W);

impl<W: Write> Writer<W> {
    pub fn new(mut inner: W) -> io::Result<Self> {
        inner.write_all(MAGIC)?;
        Ok(Self(inner))
    }

    pub fn push(&mut self, micros: u64, payload: &[u8; PAYLOAD_LEN]) -> io::Result<()> {
        self.0.write_all(&micros.to_le_bytes())?;
        self.0.write_all(payload)
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[derive(Debug)]
pub struct Reader<R: Read>(R);

impl<R: Read> Reader<R> {
    pub fn new(mut inner: R) -> io::Result<Self> {
        let mut magic = [0; 8];
        inner.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not a g7gyro capture"));
        }
        Ok(Self(inner))
    }
}

impl<R: Read> Iterator for Reader<R> {
    type Item = (u64, [u8; PAYLOAD_LEN]);

    /// Ends at the first incomplete record, so an interrupted capture stays usable.
    fn next(&mut self) -> Option<Self::Item> {
        let mut micros = [0; 8];
        let mut payload = [0; PAYLOAD_LEN];
        self.0.read_exact(&mut micros).ok()?;
        self.0.read_exact(&mut payload).ok()?;
        Some((u64::from_le_bytes(micros), payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_tolerates_truncation() {
        let mut file = Vec::new();
        let mut writer = Writer::new(&mut file).unwrap();
        writer.push(5, &[1; 60]).unwrap();
        writer.push(16_005, &[2; 60]).unwrap();
        writer.finish().unwrap();
        file.truncate(file.len() - 1);
        let records: Vec<_> = Reader::new(file.as_slice()).unwrap().collect();
        assert_eq!(records, [(5, [1; 60])]);
        assert!(Reader::new(&b"nonsense"[..]).is_err());
    }
}
