//! Asks for the arguments that an action needs, one page after the other.

use super::{Choice, Content, Then};
use crate::actions::args::readable;
use crate::actions::{self, Call};
use crate::keymap;
use crate::remote;
use crate::workspace::Workspace;
use dinorex_ui::picker::{Item, Mode, Page, Section};
use gpui::{App, Context, SharedString};
use serde_json::Value;

pub struct Arguments {
    call: Call,
    title: SharedString,
    /// The ones that are still missing. The first one is asked here.
    missing: Vec<Argument>,
}

#[derive(Clone, Debug, PartialEq)]
struct Argument {
    name: String,
    kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    OneOf(Vec<String>),
    Yes,
    Whole,
    Number,
    Text,
    /// The name of a mode of `init.lua`.
    Mode,
    /// The id of a session.
    Session,
}

/// What the JSON Schema of an action requires.
fn required(schema: &Value) -> Vec<Argument> {
    let names = schema["required"].as_array().into_iter().flatten();
    let argument = |name: &str| {
        let schema = &schema["properties"][name];
        let values = schema["enum"].as_array().map(|values| {
            let texts = values.iter().filter_map(Value::as_str);
            texts.map(str::to_owned).collect()
        });
        let kind = match (values, schema["type"].as_str()) {
            (Some(values), _) => Kind::OneOf(values),
            (None, Some("boolean")) => Kind::Yes,
            (None, Some("integer")) => Kind::Whole,
            (None, Some("number")) => Kind::Number,
            _ => Kind::Text,
        };
        Argument {
            name: name.to_owned(),
            kind,
        }
    };
    names.filter_map(Value::as_str).map(argument).collect()
}

impl Arguments {
    /// `None` when the action has all that it needs.
    pub fn of(call: &Call, cx: &App) -> Option<Self> {
        if remote::asking_key(call, cx).is_some() {
            return None;
        }
        let schema = match actions::find(&call.name) {
            Some(action) => action.schema()?,
            None => keymap::get(cx).server_action(&call.name)?.args.clone()?,
        };
        let mut missing = required(&schema);
        missing.retain(|argument| !call.args.0.contains_key(&argument.name));
        match (&*call.name, missing.first_mut()) {
            ("client.mode.enter", Some(name)) => name.kind = Kind::Mode,
            ("session.select", Some(session)) => session.kind = Kind::Session,
            _ => {}
        }
        (!missing.is_empty()).then(|| Self {
            call: call.clone(),
            title: actions::title(call, cx),
            missing,
        })
    }

    fn choices(&self, workspace: &Workspace, cx: &App) -> Vec<Item> {
        let choices: Vec<(String, String)> = match &self.missing[0].kind {
            Kind::OneOf(values) => {
                let choice = |value: &String| (value.clone(), readable(value));
                values.iter().map(choice).collect()
            }
            Kind::Yes => vec![("true".into(), "Yes".into()), ("false".into(), "No".into())],
            Kind::Mode => {
                let modes = keymap::get(cx).keymap().modes.iter();
                let choice = |mode: &crate::keymap::Mode| (mode.name.clone(), readable(&mode.name));
                modes.map(choice).collect()
            }
            Kind::Session => {
                let sessions = workspace.core().read(cx).state().sessions.iter();
                sessions
                    .map(|session| (session.id.to_string(), session.label.clone()))
                    .collect()
            }
            Kind::Whole | Kind::Number | Kind::Text => Vec::new(),
        };
        let item = |(id, title): (String, String)| {
            let call = self.with(&id);
            let why_not = call.and_then(|call| self.refusal(&call, workspace, cx));
            let item = Item::new(id, title);
            match why_not {
                Some(why) => item.disabled(why),
                None => item,
            }
        };
        choices.into_iter().map(item).collect()
    }

    /// The action with this value for the argument. `None` when it is not a value for it.
    fn with(&self, value: &str) -> Option<Call> {
        let Argument { name, kind } = &self.missing[0];
        let value = match kind {
            Kind::Yes => Value::Bool(value == "true"),
            Kind::Whole => value.trim().parse::<i64>().ok()?.into(),
            Kind::Number => value.trim().replace(',', ".").parse::<f64>().ok()?.into(),
            _ => value.into(),
        };
        Some(self.call.clone().with(name, value))
    }

    /// Why the action cannot run, once it has everything.
    fn refusal(&self, call: &Call, workspace: &Workspace, cx: &App) -> Option<&'static str> {
        match self.missing.len() {
            1 => actions::why_not(call, workspace, cx),
            _ => None,
        }
    }

    fn next(&self, value: &str, workspace: &Workspace, cx: &App) -> Then {
        let Some(call) = self.with(value) else {
            return Then::Refuse("It must be a number.".into());
        };
        if let Some(why) = self.refusal(&call, workspace, cx) {
            return Then::Refuse(why.into());
        }
        match &self.missing[1..] {
            [] => Then::Run(call),
            missing => Then::Open(Box::new(Self {
                call,
                title: self.title.clone(),
                missing: missing.to_vec(),
            })),
        }
    }
}

impl Content for Arguments {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let Argument { name, kind } = &self.missing[0];
        let id = format!("argument:{name}");
        let choices = vec![Section::new(self.choices(workspace, cx))];
        let page = Page::new(id, format!("{}…", readable(name)), choices);
        let page = page.titled(self.title.clone());
        match kind {
            Kind::Whole | Kind::Number | Kind::Text => page.mode(Mode::Text {
                confirm: "Use".into(),
            }),
            _ => page,
        }
    }

    fn choose(
        &mut self,
        choice: Choice,
        workspace: &mut Workspace,
        cx: &mut Context<Workspace>,
    ) -> Then {
        match choice {
            Choice::Item(value) | Choice::Text(value) => self.next(&value, workspace, cx),
            _ => Then::Stay,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_what_is_required_is_asked() {
        let schema = json!({
            "properties": {
                "to": {"type": "string", "enum": ["left", "line_end"]},
                "count": {"type": "integer"}, "select": {"type": "boolean"},
            },
            "required": ["to", "count"],
        });
        let asked = required(&schema);
        let kinds: Vec<_> = asked.iter().map(|argument| &argument.kind).collect();
        let sides = Kind::OneOf(vec!["left".into(), "line_end".into()]);
        assert_eq!(kinds, [&sides, &Kind::Whole]);
        assert_eq!(required(&json!({"type": "object"})), []);
        assert_eq!(readable("line_end"), "Line End");
    }

    #[test]
    fn typed_values_have_the_type_of_the_argument() {
        let ask = |kind| Arguments {
            call: Call::from("client.scroll.pages"),
            title: "Scroll".into(),
            missing: vec![Argument {
                name: "count".into(),
                kind,
            }],
        };
        let value = |kind, text| Some(ask(kind).with(text)?.args.0["count"].clone());
        assert_eq!(value(Kind::Number, "0,5"), Some(json!(0.5)));
        assert_eq!(value(Kind::Whole, " 3 "), Some(json!(3)));
        assert_eq!(value(Kind::Whole, "three"), None);
        assert_eq!(value(Kind::Yes, "false"), Some(json!(false)));
        assert_eq!(value(Kind::Text, " a "), Some(json!(" a ")));
    }
}
