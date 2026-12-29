//! Puts a snapshot back together from several messages.
//!
//! Its framing is not a promise of Ghostty: a 10-byte envelope, then records with a tag (u16), a
//! length (u32) and a checksum (u32). The record with tag 6 is the last one.

use bytes::{Bytes, BytesMut};

pub(super) const MAGIC: &[u8] = b"GHOSTSNP";
const ENVELOPE: usize = 10;
const RECORD_HEADER: usize = 10;
const FINISH: u16 = 6;
/// More than the largest scrollback with images. Past it, the framing must have changed.
const MAX: usize = 512 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Snapshot {
    data: BytesMut,
    /// Where the next record starts.
    next: usize,
}

#[derive(Debug, PartialEq)]
pub(super) enum Progress {
    More,
    /// The snapshot, and the bytes that came after it.
    Done(Bytes, Bytes),
    TooLarge,
}

impl Snapshot {
    pub fn push(&mut self, data: &[u8]) -> Progress {
        self.data.extend_from_slice(data);
        self.next = self.next.max(ENVELOPE);
        while let Some(header) = self.data.get(self.next..self.next + RECORD_HEADER) {
            let tag = u16::from_le_bytes([header[0], header[1]]);
            let length = u32::from_le_bytes([header[2], header[3], header[4], header[5]]);
            let end = self.next + RECORD_HEADER + length as usize;
            if end > MAX {
                return Progress::TooLarge;
            }
            if tag == FINISH {
                if self.data.len() < end {
                    return Progress::More;
                }
                let mut data = std::mem::take(&mut self.data).freeze();
                let rest = data.split_off(end);
                return Progress::Done(data, rest);
            }
            self.next = end;
        }
        Progress::More
    }
}

#[cfg(test)]
pub(super) fn sample() -> Vec<u8> {
    let mut data = MAGIC.to_vec();
    data.extend(1u16.to_le_bytes());
    for (tag, payload) in [(1u16, &b"head"[..]), (2, b"\x1b_rex1;"), (FINISH, b"")] {
        data.extend(tag.to_le_bytes());
        data.extend((payload.len() as u32).to_le_bytes());
        data.extend([0; 4]);
        data.extend(payload);
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_at_the_last_record_wherever_it_is_cut() {
        let snapshot = sample();
        let mut stream = snapshot.clone();
        stream.extend(b"after");
        for cut in 0..=stream.len() {
            let mut reader = Snapshot::default();
            let mut rest = Vec::new();
            let mut found = None;
            for part in [&stream[..cut], &stream[cut..]] {
                if found.is_some() {
                    rest.extend(part);
                    continue;
                }
                if let Progress::Done(data, after) = reader.push(part) {
                    found = Some(data);
                    rest.extend(after);
                }
            }
            assert_eq!(found.unwrap(), snapshot);
            assert_eq!(rest, b"after");
        }
    }

    #[test]
    fn stops_at_an_absurd_length() {
        let mut data = MAGIC.to_vec();
        data.extend([1, 0, 1, 0, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
        assert_eq!(Snapshot::default().push(&data), Progress::TooLarge);
    }
}
