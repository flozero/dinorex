//! Reads messages with deep layouts.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Deserializer, Error};

/// Each split of a long chain is two levels deeper, and serde_json stops at 128. A limit is still
/// needed: reading takes stack for each level.
const DEEPEST: usize = 1024;

pub fn read<T: DeserializeOwned>(text: &str) -> Result<T, Error> {
    let first = serde_json::from_str(text);
    if first.is_ok() || depth(text) > DEEPEST {
        return first;
    }
    let mut deep = Deserializer::from_str(text);
    deep.disable_recursion_limit();
    let value = T::deserialize(&mut deep)?;
    deep.end()?;
    Ok(value)
}

fn depth(text: &str) -> usize {
    let (mut depth, mut deepest) = (0usize, 0);
    let (mut in_string, mut escaped) = (false, false);
    for byte in text.bytes() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = in_string,
            b'"' => in_string = !in_string,
            _ if in_string => {}
            b'[' | b'{' => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn nested(levels: usize) -> String {
        format!("{}{}", "[".repeat(levels), "]".repeat(levels))
    }

    #[test]
    fn long_chains_of_splits_are_read() {
        assert!(read::<Value>(&nested(DEEPEST)).is_ok());
        assert!(read::<Value>(&nested(DEEPEST + 1)).is_err());
        assert!(read::<Value>(&format!("{} 1", nested(200))).is_err());
    }

    #[test]
    fn brackets_in_text_do_not_count() {
        assert_eq!(depth(r#"{"a": "[[[\"[[", "b": [1]}"#), 2);
    }
}
