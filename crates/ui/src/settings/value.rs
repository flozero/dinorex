//! How the values of the settings are written in the file.

use gpui::{Pixels, SharedString, px};
use serde_json::{Number, Value};
use std::time::Duration;

/// One answer of a setting that has a fixed list of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    /// In the file and in scripts.
    pub name: &'static str,
    pub label: &'static str,
}

/// A value that the file can hold.
pub trait Stored: Sized {
    /// `None` for a value of another kind.
    fn read(value: &Value) -> Option<Self>;
    fn write(&self) -> Value;
}

/// Written as a person would: `13`, not `13.0`, and `0.6`, not `0.6000000238418579`.
pub fn number(value: f64) -> Value {
    let rounded = (value * 1000.).round() / 1000.;
    if rounded.fract() == 0. {
        return Value::from(rounded as i64);
    }
    Number::from_f64(rounded).map_or(Value::Null, Value::Number)
}

impl Stored for bool {
    fn read(value: &Value) -> Option<Self> {
        value.as_bool()
    }

    fn write(&self) -> Value {
        (*self).into()
    }
}

impl Stored for f32 {
    fn read(value: &Value) -> Option<Self> {
        value.as_f64().map(|value| value as f32)
    }

    fn write(&self) -> Value {
        number((*self).into())
    }
}

impl Stored for usize {
    fn read(value: &Value) -> Option<Self> {
        value.as_u64().map(|value| value as usize)
    }

    fn write(&self) -> Value {
        (*self).into()
    }
}

impl Stored for Pixels {
    fn read(value: &Value) -> Option<Self> {
        f32::read(value).map(px)
    }

    fn write(&self) -> Value {
        self.as_f32().write()
    }
}

/// In seconds.
impl Stored for Duration {
    fn read(value: &Value) -> Option<Self> {
        Duration::try_from_secs_f64(value.as_f64()?).ok()
    }

    fn write(&self) -> Value {
        number(self.as_secs_f64())
    }
}

impl Stored for SharedString {
    fn read(value: &Value) -> Option<Self> {
        value.as_str().map(|text| text.trim().to_owned().into())
    }

    fn write(&self) -> Value {
        self.as_str().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_are_short() {
        assert_eq!(px(13.).write(), json!(13));
        assert_eq!(0.7_f32.write(), json!(0.7));
        assert_eq!(Duration::from_millis(600).write(), json!(0.6));
    }

    #[test]
    fn another_kind_of_value_is_refused() {
        assert_eq!(bool::read(&json!("yes")), None);
        assert_eq!(usize::read(&json!(-1)), None);
        assert_eq!(Duration::read(&json!(-1)), None);
        assert_eq!(SharedString::read(&json!(3)), None);
    }
}
