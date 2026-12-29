//! The actions of copy mode: how Rex writes what the terminal view does there.

use super::{Args, Call};
use dinorex_term_view::{CopyModeAction, Motion, Selecting, Toward};

const MOTIONS: [(&str, Motion); 27] = [
    ("left", Motion::Left),
    ("right", Motion::Right),
    ("up", Motion::Up),
    ("down", Motion::Down),
    ("word_forward", Motion::WordForward),
    ("word_backward", Motion::WordBackward),
    ("word_end", Motion::WordEnd),
    ("big_word_forward", Motion::BigWordForward),
    ("big_word_backward", Motion::BigWordBackward),
    ("big_word_end", Motion::BigWordEnd),
    ("line_start", Motion::LineStart),
    ("line_first_non_blank", Motion::LineFirstNonBlank),
    ("line_end", Motion::LineEnd),
    ("screen_top", Motion::ScreenTop),
    ("screen_middle", Motion::ScreenMiddle),
    ("screen_bottom", Motion::ScreenBottom),
    ("half_page_up", Motion::HalfPageUp),
    ("half_page_down", Motion::HalfPageDown),
    ("page_up", Motion::PageUp),
    ("page_down", Motion::PageDown),
    ("scroll_up", Motion::ScrollUp),
    ("scroll_down", Motion::ScrollDown),
    ("history_top", Motion::HistoryTop),
    ("history_bottom", Motion::HistoryBottom),
    ("paragraph_backward", Motion::ParagraphBackward),
    ("paragraph_forward", Motion::ParagraphForward),
    ("matching_bracket", Motion::MatchingBracket),
];

pub const fn names() -> [&'static str; MOTIONS.len()] {
    let mut names = [""; MOTIONS.len()];
    let mut at = 0;
    while at < names.len() {
        names[at] = MOTIONS[at].0;
        at += 1;
    }
    names
}

const SELECTIONS: [(&str, Selecting); 3] = [
    ("char", Selecting::Characters),
    ("line", Selecting::Lines),
    ("block", Selecting::Block),
];

/// What the view must do for an action with these arguments. They were checked before.
pub fn read(name: &str, args: &Args) -> Option<CopyModeAction> {
    let is = |argument: &str, value: &str| args.text(argument) == Some(value);
    let is_same = is("direction", "same");
    let forward = is("direction", "forward");
    Some(match name {
        "pane.copy_mode.move" => {
            let motion = value(&MOTIONS, args.text("to")?)?;
            match args.yes("select") {
                Some(true) => CopyModeAction::SelectTo(motion),
                _ => CopyModeAction::Move(motion),
            }
        }
        "pane.copy_mode.select" => CopyModeAction::Select(value(&SELECTIONS, args.text("mode")?)?),
        "pane.copy_mode.swap_ends" => CopyModeAction::SwapEnds,
        "pane.copy_mode.yank" => CopyModeAction::Yank,
        "pane.copy_mode.copy_to_line_end" => CopyModeAction::CopyToLineEnd,
        "pane.copy_mode.search" if forward => CopyModeAction::Search(Toward::Newer),
        "pane.copy_mode.search" => CopyModeAction::Search(Toward::Older),
        "pane.copy_mode.search_again" if is_same => CopyModeAction::SearchAgain,
        "pane.copy_mode.search_again" => CopyModeAction::SearchOpposite,
        "pane.copy_mode.find" => CopyModeAction::FindCharacter {
            forward,
            till: args.yes("till").unwrap_or(false),
        },
        "pane.copy_mode.find_again" if is_same => CopyModeAction::FindCharacterAgain,
        "pane.copy_mode.find_again" => CopyModeAction::FindCharacterOpposite,
        "pane.copy_mode.count" => {
            let digit = args.whole("digit").filter(|digit| *digit < 10)?;
            CopyModeAction::Digit(u8::try_from(digit).ok()?)
        }
        "pane.copy_mode.exit" => CopyModeAction::Leave,
        _ => return None,
    })
}

/// The action that does this, for the default shortcuts.
pub fn write(action: CopyModeAction) -> Call {
    let direction =
        |name: &'static str, direction: &str| Call::from(name).with("direction", direction);
    let side = |forward| if forward { "forward" } else { "backward" };
    let to = |motion| {
        let found = MOTIONS.iter().find(|(_, other)| *other == motion);
        let name = found.map_or("", |(name, _)| name);
        Call::from("pane.copy_mode.move").with("to", name)
    };
    match action {
        CopyModeAction::Move(motion) => to(motion),
        CopyModeAction::SelectTo(motion) => to(motion).with("select", true),
        CopyModeAction::Select(selecting) => {
            let found = SELECTIONS.iter().find(|(_, other)| *other == selecting);
            let mode = found.map_or("", |(name, _)| name);
            Call::from("pane.copy_mode.select").with("mode", mode)
        }
        CopyModeAction::SwapEnds => "pane.copy_mode.swap_ends".into(),
        CopyModeAction::Yank => "pane.copy_mode.yank".into(),
        CopyModeAction::CopyToLineEnd => "pane.copy_mode.copy_to_line_end".into(),
        CopyModeAction::Search(toward) => {
            direction("pane.copy_mode.search", side(toward == Toward::Newer))
        }
        CopyModeAction::SearchAgain => direction("pane.copy_mode.search_again", "same"),
        CopyModeAction::SearchOpposite => direction("pane.copy_mode.search_again", "opposite"),
        CopyModeAction::FindCharacter { forward, till } => {
            let find = direction("pane.copy_mode.find", side(forward));
            if till { find.with("till", true) } else { find }
        }
        CopyModeAction::FindCharacterAgain => direction("pane.copy_mode.find_again", "same"),
        CopyModeAction::FindCharacterOpposite => direction("pane.copy_mode.find_again", "opposite"),
        CopyModeAction::Digit(digit) => Call::from("pane.copy_mode.count").with("digit", digit),
        CopyModeAction::Leave => "pane.copy_mode.exit".into(),
    }
}

fn value<T: Copy>(names: &[(&str, T)], name: &str) -> Option<T> {
    let found = names.iter().find(|(other, _)| *other == name);
    found.map(|(_, value)| *value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions;
    use dinorex_term_view::COPY_MODE_KEYS;

    #[test]
    fn every_default_key_has_an_action_of_the_list() {
        for (key, action) in COPY_MODE_KEYS {
            let call = write(*action);
            let known = actions::find(&call.name).unwrap();
            assert_eq!(known.check(&call.args), Ok(()), "{key}");
            assert_eq!(read(&call.name, &call.args), Some(*action), "{key}");
        }
    }

    #[test]
    fn the_list_has_every_motion() {
        for (name, motion) in MOTIONS {
            let call = write(CopyModeAction::Move(motion));
            assert_eq!(call.args.text("to"), Some(name));
            let known = actions::find("pane.copy_mode.move").unwrap();
            assert_eq!(known.check(&call.args), Ok(()));
        }
    }
}
