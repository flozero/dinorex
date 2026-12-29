//! The find bar and copy mode when there are several panes, and when their pane closes or moves.

use super::keys::Keyboard;
use super::*;

impl Keyboard<'_> {
    /// Whether the current pane has the find bar, and whether it is in copy mode.
    fn state(&mut self) -> (bool, bool) {
        self.app.workspace(0, |workspace, _, cx| {
            (workspace.is_finding(cx), workspace.is_copying(cx))
        })
    }

    fn move_pane_to_other_tab(&mut self) {
        self.press("ctrl-shift-p");
        self.write("move pane to tab");
        // The first one is a new tab.
        self.press("enter down enter");
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn each_pane_has_its_find_bar(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.press("ctrl-shift-f o n e alt-d");
    assert_eq!(test.state(), (false, false));
    test.types_in_the_terminal("second");
    test.press("ctrl-shift-f");
    assert_eq!(test.state(), (true, false));
    test.press("ctrl-alt-left");
    assert_eq!(test.state(), (true, false));
    // Clicks and shortcuts leave the text of the first bar alone.
    test.types_in_the_terminal("first");
    test.press("ctrl-shift-f escape");
    assert_eq!(test.state(), (false, false));
    test.types_in_the_terminal("closed");
    test.press("ctrl-alt-right");
    assert_eq!(test.state(), (true, false));
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_pane_that_closes_gives_the_keyboard_to_the_next_one(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    for (keys, word) in [("ctrl-shift-f", "found"), ("ctrl-shift-m", "copied")] {
        test.press("alt-d");
        test.press(keys);
        assert_ne!(test.state(), (false, false));
        test.press("alt-w");
        assert_eq!(test.panes().0.len(), 1);
        assert_eq!(test.state(), (false, false));
        test.types_in_the_terminal(word);
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn a_pane_that_moves_keeps_the_keyboard(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 2, cx);
    test.press("alt-d");
    test.press("ctrl-shift-f");
    test.move_pane_to_other_tab();
    // Its bar comes with it. The terminal has the keyboard.
    assert_eq!(test.panes().0.len(), 2);
    assert_eq!(test.state(), (true, false));
    test.types_in_the_terminal("moved");
    test.press("ctrl-shift-f escape ctrl-shift-m");
    assert_eq!(test.state(), (false, true));
    test.press("ctrl-shift-tab alt-d ctrl-tab");
    assert_eq!(test.state(), (false, true));
    test.press("escape");
    assert_eq!(test.state(), (false, false));
    test.types_in_the_terminal("left");
}
