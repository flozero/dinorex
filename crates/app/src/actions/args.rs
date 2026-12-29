//! The arguments of an action: what it takes, and the values it is given.

use rex_client::Toward;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The arguments someone gives, such as `{"direction": "right"}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Args(pub Map<String, Value>);

/// An argument that an action takes.
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Text,
    Yes,
    Whole,
    Number,
    /// A number greater than 0.
    Size,
    OneOf(&'static [&'static str]),
    /// Names and values, that something else checks.
    Table,
}

pub const fn needs(name: &'static str, kind: Kind) -> Param {
    Param {
        name,
        kind,
        required: true,
    }
}

pub const fn may_have(name: &'static str, kind: Kind) -> Param {
    Param {
        name,
        kind,
        required: false,
    }
}

impl Kind {
    fn accepts(self, value: &Value) -> bool {
        match self {
            Self::Text => value.is_string(),
            Self::Yes => value.is_boolean(),
            Self::Whole => whole(value).is_some(),
            Self::Number => value.is_number(),
            Self::Size => value.as_f64().is_some_and(|value| value > 0.),
            Self::Table => value.is_object(),
            Self::OneOf(names) => value.as_str().is_some_and(|value| names.contains(&value)),
        }
    }

    fn says(self) -> String {
        match self {
            Self::Text => "a text".to_owned(),
            Self::Yes => "true or false".to_owned(),
            Self::Whole => "a whole number".to_owned(),
            Self::Number => "a number".to_owned(),
            Self::Size => "a number greater than 0".to_owned(),
            Self::Table => "a table".to_owned(),
            Self::OneOf(names) => format!("one of {}", names.join(", ")),
        }
    }

    fn schema(self) -> Value {
        match self {
            Self::Text => json!({"type": "string"}),
            Self::Yes => json!({"type": "boolean"}),
            Self::Whole => json!({"type": "integer"}),
            Self::Number => json!({"type": "number"}),
            Self::Size => json!({"type": "number", "exclusiveMinimum": 0}),
            Self::Table => json!({"type": "object"}),
            Self::OneOf(names) => json!({"type": "string", "enum": names}),
        }
    }
}

/// `word_forward` is `Word Forward` for people.
pub fn readable(name: &str) -> String {
    let words = name.split(['_', ' ']).filter(|word| !word.is_empty());
    let capital = |word: &str| {
        let mut letters = word.chars();
        let first = letters.next().map(|first| first.to_uppercase().to_string());
        first.unwrap_or_default() + letters.as_str()
    };
    words.map(capital).collect::<Vec<_>>().join(" ")
}

/// Lua and the command line can write 2 as 2.0.
fn whole(value: &Value) -> Option<i64> {
    let number = value.as_f64().filter(|number| number.fract() == 0.)?;
    value.as_i64().or(Some(number as i64))
}

/// Says what is wrong with these arguments, if anything is.
pub fn check(params: &[Param], args: &Args) -> Result<(), String> {
    for name in args.0.keys() {
        if !params.iter().any(|param| param.name == name) {
            return Err(format!("There is no argument \"{name}\"."));
        }
    }
    for Param {
        name,
        kind,
        required,
    } in params
    {
        match args.get(name) {
            Some(value) if !kind.accepts(value) => {
                return Err(format!("The argument \"{name}\" must be {}.", kind.says()));
            }
            None if *required => return Err(format!("The argument \"{name}\" is missing.")),
            _ => {}
        }
    }
    Ok(())
}

/// The JSON Schema of the arguments, for the server.
pub fn schema(params: &[Param]) -> Value {
    let properties: Map<_, _> = params
        .iter()
        .map(|param| (param.name.to_owned(), param.kind.schema()))
        .collect();
    let required = params.iter().filter(|param| param.required);
    let required: Vec<_> = required.map(|param| param.name).collect();
    json!({
        "type": "object", "properties": properties, "required": required,
        "additionalProperties": false,
    })
}

/// What an action reads, after [`check`].
impl Args {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name).filter(|value| !value.is_null())
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.get(name)?.as_str()
    }

    pub fn yes(&self, name: &str) -> Option<bool> {
        self.get(name)?.as_bool()
    }

    pub fn whole(&self, name: &str) -> Option<i64> {
        whole(self.get(name)?)
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        self.get(name)?.as_f64()
    }

    /// `None` for `auto` too.
    pub fn direction(&self) -> Option<Toward> {
        Some(match self.text("direction")? {
            "left" => Toward::Left,
            "right" => Toward::Right,
            "up" => Toward::Up,
            "down" => Toward::Down,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESIZE: &[Param] = &[
        needs("direction", Kind::OneOf(&["left", "right"])),
        may_have("amount", Kind::Size),
        may_have("count", Kind::Whole),
    ];

    fn args(value: Value) -> Args {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn wrong_arguments_are_explained() {
        let check = |value| check(RESIZE, &args(value));
        assert_eq!(check(json!({"direction": "left", "amount": 2.5})), Ok(()));
        assert_eq!(check(json!({"direction": "left", "amount": null})), Ok(()));
        let wrong = |value| check(value).unwrap_err();
        assert!(wrong(json!({})).contains("missing"));
        assert!(wrong(json!({"direction": "in"})).contains("one of left, right"));
        assert!(wrong(json!({"direction": "left", "amount": 0})).contains("greater than 0"));
        assert!(wrong(json!({"direction": "left", "count": 1.5})).contains("whole"));
        assert!(wrong(json!({"direction": "left", "speed": 1})).contains("speed"));
    }

    #[test]
    fn values_are_read_by_type() {
        let args = args(json!({"direction": "left", "count": 2.0, "amount": 3}));
        assert_eq!(args.direction(), Some(Toward::Left));
        assert_eq!(
            (args.whole("count"), args.number("amount")),
            (Some(2), Some(3.))
        );
        assert_eq!(args.text("name"), None);
    }

    #[test]
    fn the_schema_says_what_is_required() {
        let schema = schema(RESIZE);
        assert_eq!(schema["required"], json!(["direction"]));
        assert_eq!(schema["properties"]["amount"]["type"], "number");
    }
}
