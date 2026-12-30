//! An action for each setting, with the names and the arguments of the Mac app. The list of the
//! settings makes them: a setting that becomes ready has its action at once.

use super::args::{Args, Kind, Param, may_have, needs};
use super::{Action, Category};
use crate::core::origins;
use dinorex_ui::settings::list::{self, Control, Range, Setting};
use dinorex_ui::{Settings, change_setting, listed, number, reset_setting};
use gpui::App;
use serde_json::Value;

const START: &str = "client.setting.";

const YES: &[Param] = &[may_have("value", Kind::Yes)];
const TEXT: &[Param] = &[needs("value", Kind::Text)];
const NUMBER: &[Param] = &[
    may_have("value", Kind::Number),
    may_have("increase", Kind::Number),
    may_have("decrease", Kind::Number),
    may_have("reset", Kind::Yes),
];

/// They are made once: what they borrow is never freed.
pub fn actions() -> impl Iterator<Item = Action> {
    list::settings()
        .filter(|setting| setting.is_ready())
        .map(action)
}

fn action(setting: &'static Setting) -> Action {
    let words = format!("setting {} {}", setting.words, setting.description);
    Action {
        name: format!("{START}{}", setting.name).leak(),
        title: setting.title,
        category: Category::Settings,
        keywords: words.leak(),
        params: params(setting),
        repeats: matches!(setting.control, Control::Number(_) | Control::Share),
        setting: Some(setting),
        ..Action::EMPTY
    }
}

fn params(setting: &Setting) -> &'static [Param] {
    match setting.control {
        Control::Switch => YES,
        Control::Choices(choices) | Control::Colors(choices) => {
            let names: Vec<_> = choices.iter().map(|choice| choice.name).collect();
            vec![may_have("value", Kind::OneOf(names.leak()))].leak()
        }
        Control::Number(_) | Control::Share => NUMBER,
        _ => TEXT,
    }
}

/// The error is a sentence for the user.
pub fn perform(setting: &'static Setting, args: &Args, cx: &mut App) -> Result<(), String> {
    if args.yes("reset") == Some(true) {
        return reset_setting(setting.name, cx);
    }
    let now = setting.value(Settings::get(cx)).unwrap_or_default();
    let value = new_value(setting, &now, args)?;
    change_setting(setting.name, value, cx)
}

fn new_value(setting: &Setting, now: &Value, args: &Args) -> Result<Value, String> {
    let given = args.0.get("value");
    match setting.control {
        Control::Switch => Ok(given.cloned().unwrap_or((*now != true).into())),
        // Without a value, the next choice, around the end.
        Control::Choices(choices) | Control::Colors(choices) => {
            let index = choices.iter().position(|choice| *now == choice.name);
            let next = index.map_or(0, |index| (index + 1) % choices.len());
            Ok(given.cloned().unwrap_or(choices[next].name.into()))
        }
        Control::Number(range) => stepped(range, now, args),
        Control::Share => {
            let range = Range {
                min: 0.,
                max: 1.,
                step: 0.05,
                unit: "%",
            };
            stepped(range, now, args)
        }
        Control::Origins => {
            let text = given.and_then(Value::as_str).unwrap_or_default();
            let before: Vec<_> = listed(now.as_str().unwrap_or_default()).collect();
            for origin in listed(text).filter(|origin| !before.contains(origin)) {
                let origin = origins::read(origin)?;
                if origins::every_site_under(&origin).is_some() {
                    // It asks before.
                    return Err("Allow every site under a name in Settings > Developer.".into());
                }
            }
            Ok(text.into())
        }
        _ => Ok(given.cloned().unwrap_or_default()),
    }
}

/// `increase` and `decrease` count steps.
fn stepped(range: Range, now: &Value, args: &Args) -> Result<Value, String> {
    let given = |name: &str| args.number(name);
    let steps = given("increase").unwrap_or(0.) - given("decrease").unwrap_or(0.);
    let has_steps = given("increase").is_some() || given("decrease").is_some();
    let value = match given("value") {
        Some(value) => value,
        None if has_steps => now.as_f64().unwrap_or_default() + steps * range.step,
        None => return Err("It needs value, increase, decrease or reset.".to_owned()),
    };
    Ok(number(value.clamp(range.min, range.max)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn next(name: &str, now: Value, args: Value) -> Result<Value, String> {
        let args = serde_json::from_value(args).expect("arguments");
        new_value(list::find(name).expect("a setting"), &now, &args)
    }

    #[test]
    fn without_a_value_a_setting_goes_to_the_next_one() {
        let ligatures = "terminal.advanced_fonts.ligatures";
        assert_eq!(next(ligatures, json!(true), json!({})), Ok(json!(false)));
        let same = json!({"value": true});
        assert_eq!(next(ligatures, json!(true), same), Ok(json!(true)));
        let density = "interface.panes.density";
        assert_eq!(
            next(density, json!("comfortable"), json!({})),
            Ok(json!("compact"))
        );
        assert_eq!(
            next(density, json!("compact"), json!({})),
            Ok(json!("comfortable"))
        );
    }

    #[test]
    fn no_action_allows_a_whole_domain() {
        let origins = "developer.web_origins";
        let next = |now: &str, value: &str| next(origins, json!(now), json!({"value": value}));
        let (site, all) = ("https://a.example", "https://*.a.example");
        assert_eq!(next("", site), Ok(json!(site)));
        assert!(next("", all).is_err());
        assert!(next(site, "*").is_err());
        assert_eq!(next(all, all), Ok(json!(all)));
        assert_eq!(next(all, ""), Ok(json!("")));
    }

    #[test]
    fn numbers_go_by_steps_and_stay_in_their_range() {
        let spacing = "terminal.typography.line_height";
        let step = |args| next(spacing, json!(0.1), args);
        assert_eq!(step(json!({"increase": 2})), Ok(json!(0.2)));
        assert_eq!(step(json!({"decrease": 1})), Ok(json!(0.05)));
        assert_eq!(step(json!({"value": 7})), Ok(json!(1)));
        assert!(step(json!({})).is_err());
    }
}
