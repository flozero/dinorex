//! The lines of a program that carries what another computer says. It can say anything, for ever.

use tokio::io::{self, AsyncBufReadExt, AsyncRead, BufReader};

/// What is after this in a line is dropped.
pub(super) const LONGEST_LINE: usize = 256 * 1024;

pub(super) struct Lines<R> {
    input: BufReader<R>,
    line: Vec<u8>,
}

impl<R: AsyncRead + Unpin> Lines<R> {
    pub fn new(input: R) -> Self {
        Lines {
            input: BufReader::new(input),
            line: Vec::new(),
        }
    }

    /// `None` at the end. It can be dropped and called again: nothing is lost.
    pub async fn next(&mut self) -> io::Result<Option<String>> {
        loop {
            let read = self.input.fill_buf().await?;
            let end = read.iter().position(|byte| *byte == b'\n');
            let part = &read[..end.unwrap_or(read.len())];
            let room = LONGEST_LINE - self.line.len();
            self.line.extend_from_slice(&part[..part.len().min(room)]);
            let is_over = read.is_empty();
            let used = part.len() + usize::from(end.is_some());
            self.input.consume(used);
            if end.is_some() || (is_over && !self.line.is_empty()) {
                let line = std::mem::take(&mut self.line);
                return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
            }
            if is_over {
                return Ok(None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn a_line_takes_a_known_room() {
        let mut lines = Lines::new(&b"one\n\ntwo"[..]);
        assert_eq!(lines.next().await.unwrap().as_deref(), Some("one"));
        assert_eq!(lines.next().await.unwrap().as_deref(), Some(""));
        assert_eq!(lines.next().await.unwrap().as_deref(), Some("two"));
        assert_eq!(lines.next().await.unwrap(), None);

        let endless = io::repeat(b'x').take(50 * LONGEST_LINE as u64);
        let mut lines = Lines::new(endless.chain(&b"\nnext\n"[..]));
        assert_eq!(lines.next().await.unwrap().unwrap().len(), LONGEST_LINE);
        assert_eq!(lines.next().await.unwrap().as_deref(), Some("next"));
    }

    #[tokio::test]
    async fn a_dropped_wait_loses_nothing() {
        let (mut writer, reader) = io::duplex(64);
        let mut lines = Lines::new(reader);
        writer.write_all(b"half").await.unwrap();
        tokio::select! {
            biased;
            _ = lines.next() => panic!("the line has no end yet"),
            _ = tokio::task::yield_now() => {}
        }
        writer.write_all(b" and half\n").await.unwrap();
        let line = lines.next().await.unwrap();
        assert_eq!(line.as_deref(), Some("half and half"));
    }
}
