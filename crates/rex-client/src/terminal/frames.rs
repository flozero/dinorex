//! The first messages of a data connection. Numbers are little-endian.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

pub(crate) const TERMINAL_PROTOCOL: &str = "rex.data.terminal.v1";

type Token = [u8; 16];

/// Starts a stream. `None` when the ticket is not one.
pub(crate) fn hello(ticket: &str) -> Option<Vec<u8>> {
    let ticket: Token = URL_SAFE_NO_PAD.decode(ticket).ok()?.try_into().ok()?;
    let mut frame = vec![0x01];
    frame.extend(ticket);
    Some(frame)
}

/// Goes on with a stream after `received` bytes.
pub(crate) fn resume(token: &Token, received: u64) -> Vec<u8> {
    let mut frame = vec![0x02];
    frame.extend(token);
    frame.extend(received.to_le_bytes());
    frame
}

#[derive(PartialEq)]
pub(crate) enum Reply {
    Welcome { token: Token, nonce: u64 },
    Rejected(u8),
}

/// The client already has a connection to this terminal.
pub(crate) const ALREADY_OPEN: u8 = 0x02;

pub(crate) fn parse_reply(frame: &[u8]) -> Option<Reply> {
    match frame {
        [0x82, reason, ..] => Some(Reply::Rejected(*reason)),
        // Then 3 zero bytes and how long a resume works, in milliseconds.
        [0x81, rest @ ..] if rest.len() == 31 => Some(Reply::Welcome {
            token: rest[..16].try_into().ok()?,
            nonce: u64::from_le_bytes(rest[23..].try_into().ok()?),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_holds_the_ticket() {
        let frame = hello("AAECAwQFBgcICQoLDA0ODw").unwrap();
        assert_eq!(frame[0], 1);
        assert_eq!(frame[1..], (0..16).collect::<Vec<u8>>());
        assert_eq!(hello("too short"), None);
    }

    #[test]
    fn resume_counts_the_bytes() {
        let frame = resume(&[7; 16], 0x0102);
        assert_eq!(frame.len(), 25);
        assert_eq!(frame[17..], [2, 1, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn reads_the_replies() {
        let mut welcome = vec![0x81];
        welcome.extend([9; 16]);
        welcome.extend([0; 3]);
        welcome.extend(60_000u32.to_le_bytes());
        welcome.extend(42u64.to_le_bytes());
        let expected = Reply::Welcome {
            token: [9; 16],
            nonce: 42,
        };
        assert!(parse_reply(&welcome) == Some(expected));
        assert!(parse_reply(&welcome[..31]).is_none());
        assert!(parse_reply(&[0x82, 2]) == Some(Reply::Rejected(ALREADY_OPEN)));
        assert!(parse_reply(&[]).is_none());
    }
}
