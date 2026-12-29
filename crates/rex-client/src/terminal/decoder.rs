//! Turns the bytes of a terminal stream into ordered parts.

use bytes::{Buf, Bytes, BytesMut};
use memchr::memmem;
use serde::Deserialize;
use serde_json::Value;

use super::snapshot::{MAGIC, Progress, Snapshot};
use super::{StreamSize, StreamTheme, TerminalOutput};
use crate::{Error, Result};

const END: &[u8] = b"\x1b\\";
/// The server's messages are much smaller. A longer one is not a message.
const MAX_MESSAGE: usize = 64 * 1024;

/// Keeps its place between two connections of the same stream.
pub(super) struct Decoder {
    /// How a message of the server starts. The number in it is a secret of the stream, so a
    /// program cannot print a message that would be believed.
    marker: Vec<u8>,
    phase: Phase,
    /// Bytes that need the next ones to be understood.
    held: Bytes,
}

enum Phase {
    /// Nothing yet: a snapshot, or output.
    Start,
    Snapshot(Snapshot),
    Live,
}

impl Decoder {
    pub fn new(nonce: u64) -> Self {
        Decoder {
            marker: format!("\x1b_rex1;{nonce};").into_bytes(),
            phase: Phase::Start,
            held: Bytes::new(),
        }
    }

    pub fn push(&mut self, data: Bytes, out: &mut Vec<TerminalOutput>) -> Result<()> {
        let mut data = self.with_held(data);
        if let Phase::Start = self.phase {
            if data.len() < MAGIC.len() && MAGIC.starts_with(&data) {
                self.held = data;
                return Ok(());
            }
            self.phase = match data.starts_with(MAGIC) {
                true => Phase::Snapshot(Snapshot::default()),
                false => Phase::Live,
            };
        }
        if let Phase::Snapshot(snapshot) = &mut self.phase {
            match snapshot.push(&data) {
                Progress::More => return Ok(()),
                Progress::TooLarge => {
                    return Err(Error::Stream("the snapshot cannot be read".into()));
                }
                Progress::Done(snapshot, rest) => {
                    out.push(TerminalOutput::Snapshot(snapshot));
                    self.phase = Phase::Live;
                    data = rest;
                }
            }
        }
        self.live(data, out);
        Ok(())
    }

    fn with_held(&mut self, data: Bytes) -> Bytes {
        if self.held.is_empty() {
            return data;
        }
        let mut joined = BytesMut::from(&self.held[..]);
        joined.extend_from_slice(&data);
        self.held = Bytes::new();
        joined.freeze()
    }

    fn live(&mut self, mut data: Bytes, out: &mut Vec<TerminalOutput>) {
        while let Some(start) = memmem::find(&data, &self.marker) {
            push_bytes(data.split_to(start), out);
            let body = &data[self.marker.len()..];
            let Some(length) = memmem::find(body, END) else {
                if data.len() > MAX_MESSAGE {
                    push_bytes(data, out);
                } else {
                    self.held = data;
                }
                return;
            };
            out.extend(parse_message(&body[..length]));
            data.advance(self.marker.len() + length + END.len());
        }
        let complete = data.len() - marker_start(&data, &self.marker);
        self.held = data.split_off(complete);
        push_bytes(data, out);
    }
}

fn push_bytes(data: Bytes, out: &mut Vec<TerminalOutput>) {
    if !data.is_empty() {
        out.push(TerminalOutput::Bytes(data));
    }
}

/// How many bytes at the end of `data` can be the start of a marker.
fn marker_start(data: &[u8], marker: &[u8]) -> usize {
    let longest = data.len().min(marker.len() - 1);
    (1..=longest)
        .rev()
        .find(|length| data.ends_with(&marker[..*length]))
        .unwrap_or(0)
}

/// `None` for a message this client does not know, which it must skip.
fn parse_message(body: &[u8]) -> Option<TerminalOutput> {
    let message: Value = serde_json::from_slice(body).ok()?;
    match message.get("type")?.as_str()? {
        "resize" => {
            let size = StreamSize::deserialize(message).ok()?;
            (size.cols > 0 && size.rows > 0).then_some(TerminalOutput::Resize(size))
        }
        "theme" => Some(TerminalOutput::Theme(
            StreamTheme::deserialize(message).ok()?,
        )),
        "child_exited" => Some(TerminalOutput::Exited {
            code: message.get("exit_code")?.as_i64()?,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::snapshot::sample;
    use super::*;

    const RESIZE: &str = r#"{"type":"resize","cols":91,"rows":27,"cell_width_px":9,"cell_height_px":18,"owner":"client:1"}"#;

    fn message(nonce: u64, json: &str) -> Vec<u8> {
        format!("\x1b_rex1;{nonce};{json}\x1b\\").into_bytes()
    }

    /// Decodes the parts, and joins output that was only cut.
    fn decode(parts: &[&[u8]]) -> Vec<TerminalOutput> {
        let mut decoder = Decoder::new(42);
        let mut out = Vec::new();
        for part in parts {
            decoder
                .push(Bytes::copy_from_slice(part), &mut out)
                .unwrap();
        }
        let mut joined: Vec<TerminalOutput> = Vec::new();
        for item in out {
            match (joined.last_mut(), item) {
                (Some(TerminalOutput::Bytes(before)), TerminalOutput::Bytes(after)) => {
                    *before = [&before[..], &after[..]].concat().into();
                }
                (_, item) => joined.push(item),
            }
        }
        joined
    }

    fn bytes(text: &'static str) -> TerminalOutput {
        TerminalOutput::Bytes(Bytes::from_static(text.as_bytes()))
    }

    fn resize() -> TerminalOutput {
        TerminalOutput::Resize(StreamSize {
            cols: 91,
            rows: 27,
            cell_width_px: 9,
            cell_height_px: 18,
            owner: Some(ClientId::new("client:1")),
        })
    }

    use crate::ids::ClientId;

    #[test]
    fn keeps_messages_in_place_wherever_the_stream_is_cut() {
        let mut stream = sample();
        stream.extend(message(42, RESIZE));
        stream.extend(b"one");
        stream.extend(message(42, r#"{"type":"child_exited","exit_code":3}"#));
        stream.extend(b"two");
        let expected = [
            TerminalOutput::Snapshot(sample().into()),
            resize(),
            bytes("one"),
            TerminalOutput::Exited { code: 3 },
            bytes("two"),
        ];
        for cut in 0..=stream.len() {
            assert_eq!(decode(&[&stream[..cut], &stream[cut..]]), expected);
        }
    }

    #[test]
    fn a_message_printed_by_a_program_is_only_output() {
        let forged = message(1, RESIZE);
        let unfinished = b"\x1b_rex1;1;{";
        let expected = TerminalOutput::Bytes(forged.clone().into());
        assert_eq!(decode(&[&forged]), [expected]);
        // It does not hold what comes after it either.
        assert_eq!(decode(&[unfinished]).len(), 1);
    }

    #[test]
    fn skips_messages_it_does_not_know() {
        let unknown = message(42, r#"{"type":"new"}"#);
        let broken = message(42, "{");
        let empty = message(42, r#"{"type":"resize","cols":0,"rows":5}"#);
        assert_eq!(decode(&[&unknown, &broken, &empty, b"x"]), [bytes("x")]);
    }

    #[test]
    fn a_snapshot_magic_later_in_the_stream_is_output() {
        assert_eq!(decode(&[b"a", b"GHOSTSNP"]), [bytes("aGHOSTSNP")]);
    }

    #[test]
    fn a_message_without_end_is_given_back() {
        let mut stream = b"\x1b_rex1;42;".to_vec();
        stream.resize(MAX_MESSAGE + 20, b'x');
        assert_eq!(decode(&[&stream]), [TerminalOutput::Bytes(stream.into())]);
    }

    #[test]
    fn reads_a_theme() {
        let json = r#"{"type":"theme","background":"011627","palette":["1=ff0000"]}"#;
        let theme = StreamTheme {
            background: Some("011627".into()),
            palette: vec!["1=ff0000".into()],
            ..StreamTheme::default()
        };
        assert_eq!(
            decode(&[&message(42, json)]),
            [TerminalOutput::Theme(theme)]
        );
    }
}
