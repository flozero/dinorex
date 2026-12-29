//! Decides who gets the mouse: the program, or the selection and the scrollback.
//!
//! This runs where the events come from, not on the terminal's thread. So the mouse and the keys
//! reach the program in the order of the user, even while the terminal is busy.

use rex_client::{Input, Key, Mods, Mouse, MouseAction, MouseButton, Pixel, Wheel};

use crate::modes::{Modes, MouseReports};
use crate::selection::{Position, Press};

#[derive(Debug, PartialEq)]
pub(crate) enum Action {
    /// Send it to the program.
    Program(Input),
    Press(Position, Press),
    Drag {
        at: Position,
        block: bool,
    },
    Release(Position),
    ClearSelection,
    /// Scroll the view by this many rows, up if negative.
    Scroll(f64),
}

/// What is true for the terminal now.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Situation {
    pub modes: Modes,
    pub columns: u16,
    pub rows: u16,
    /// The size of a cell in the pixels of the terminal.
    pub cell: (u32, u32),
}

#[derive(Default)]
pub(crate) struct Router {
    /// The buttons that are down, and whether the program got the press.
    held: Vec<(MouseButton, bool)>,
    /// Where the pointer was last.
    at: Position,
    /// What the program was last told.
    last: Option<(Cell, Option<Pixel>)>,
    /// Parts of a row or a column that the wheel turned, not used yet.
    wheel: (f64, f64),
}

type Cell = (u32, u32);

impl Router {
    /// Returns nothing when the terminal has no use for this button: a menu or a paste can.
    pub fn press(
        &mut self,
        now: &Situation,
        button: MouseButton,
        at: Position,
        mods: Mods,
    ) -> Vec<Action> {
        self.at = at;
        self.held.retain(|(held, _)| *held != button);
        let for_program = now.modes.mouse != MouseReports::None && !mods.shift;
        if for_program {
            self.held.push((button, true));
            let press = self.report(now, MouseAction::Press, Some(button), at, mods);
            return vec![Action::ClearSelection, press];
        }
        if button != MouseButton::Left {
            return Vec::new();
        }
        self.held.push((button, false));
        let press = Press {
            extend: mods.shift,
            block: mods.alt,
        };
        vec![Action::Press(at, press)]
    }

    pub fn motion(&mut self, now: &Situation, at: Position, mods: Mods) -> Vec<Action> {
        self.at = at;
        let held = self.held.last().copied();
        if let Some((_, false)) = held {
            let block = mods.alt;
            return vec![Action::Drag { at, block }];
        }
        let wanted = match held {
            Some(_) => now.modes.mouse >= MouseReports::Drags,
            None => now.modes.mouse == MouseReports::Moves && !mods.shift,
        };
        // A hand that shakes during a click must not look like a drag.
        if !wanted || self.last == Some(place(now, at)) {
            return Vec::new();
        }
        let button = held.map(|(button, _)| button);
        vec![self.report(now, MouseAction::Motion, button, at, mods)]
    }

    pub fn release(
        &mut self,
        now: &Situation,
        button: MouseButton,
        at: Position,
        mods: Mods,
    ) -> Vec<Action> {
        // Without a press, the click was only to focus the pane.
        let Some(index) = self.held.iter().position(|(held, _)| *held == button) else {
            return Vec::new();
        };
        let (_, for_program) = self.held.remove(index);
        if !for_program {
            return vec![Action::Release(at)];
        }
        if now.modes.mouse < MouseReports::Clicks {
            return Vec::new();
        }
        vec![self.report(now, MouseAction::Release, Some(button), at, mods)]
    }

    pub fn holds_button(&self) -> bool {
        !self.held.is_empty()
    }

    /// Ends what the buttons began, where the pointer was last: their release will not come.
    pub fn let_go(&mut self, now: &Situation) -> Vec<Action> {
        let mut actions = Vec::new();
        for (button, _) in self.held.clone() {
            actions.extend(self.release(now, button, self.at, Mods::default()));
        }
        actions
    }

    /// `columns` and `rows` say how far the wheel turned, up and left if negative.
    pub fn wheel(
        &mut self,
        now: &Situation,
        columns: f64,
        rows: f64,
        at: Position,
        mods: Mods,
    ) -> Vec<Action> {
        let to_program = now.modes.mouse != MouseReports::None || now.modes.wheel_is_arrows;
        if !to_program {
            self.wheel = (0.0, 0.0);
            return vec![Action::Scroll(rows)];
        }
        let across = whole_steps(&mut self.wheel.0, columns);
        let down = whole_steps(&mut self.wheel.1, rows);
        let mut actions = Vec::new();
        if across != 0 || down != 0 {
            actions.push(Action::ClearSelection);
        }
        if now.modes.wheel_is_arrows {
            let arrow = if down < 0 { "arrow_up" } else { "arrow_down" };
            for _ in 0..down.abs() {
                actions.push(Action::Program(Input::Key(Key::press(arrow))));
            }
            return actions;
        }
        let ((x, y), _) = place(now, at);
        let mut turn = |delta_x: f64, delta_y: f64| {
            actions.push(Action::Program(Input::Wheel(Wheel {
                x,
                y,
                delta_x,
                delta_y,
                mods,
            })));
        };
        // The program gets one report for each event.
        for _ in 0..down.abs() {
            turn(0.0, f64::from(down.signum()));
        }
        for _ in 0..across.abs() {
            turn(f64::from(across.signum()), 0.0);
        }
        actions
    }

    fn report(
        &mut self,
        now: &Situation,
        action: MouseAction,
        button: Option<MouseButton>,
        at: Position,
        mods: Mods,
    ) -> Action {
        let ((x, y), pixel) = place(now, at);
        self.last = Some(((x, y), pixel));
        Action::Program(Input::Mouse(Mouse {
            action,
            button,
            x,
            y,
            pixel,
            mods,
        }))
    }
}

/// The nearest cell, and the pixel if the program wants it.
fn place(now: &Situation, at: Position) -> (Cell, Option<Pixel>) {
    let last_column = u32::from(now.columns.saturating_sub(1));
    let last_row = u32::from(now.rows.saturating_sub(1));
    // A cast from a negative number gives 0.
    let cell = ((at.x as u32).min(last_column), (at.y as u32).min(last_row));
    let pixel = now.modes.mouse_pixels.then(|| Pixel {
        x: (at.x * f64::from(now.cell.0)) as u32,
        y: (at.y * f64::from(now.cell.1)) as u32,
    });
    (cell, pixel)
}

/// Adds to what is left from before, and takes the whole steps out.
fn whole_steps(left: &mut f64, more: f64) -> i32 {
    if *left * more < 0.0 {
        *left = 0.0;
    }
    *left += more;
    let steps = left.trunc();
    *left -= steps;
    steps as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Position = Position { x: 3.5, y: 2.5 };
    const LEFT: MouseButton = MouseButton::Left;

    fn situation(mouse: MouseReports) -> Situation {
        Situation {
            modes: Modes {
                mouse,
                ..Modes::default()
            },
            columns: 80,
            rows: 24,
            cell: (10, 20),
        }
    }

    fn mods(shift: bool, alt: bool) -> Mods {
        Mods {
            shift,
            alt,
            ..Mods::default()
        }
    }

    fn mouse(action: MouseAction, button: Option<MouseButton>, x: u32, y: u32) -> Action {
        Action::Program(Input::Mouse(Mouse {
            action,
            button,
            x,
            y,
            pixel: None,
            mods: Mods::default(),
        }))
    }

    #[test]
    fn a_shell_leaves_the_mouse_to_the_selection() {
        let now = situation(MouseReports::None);
        let mut router = Router::default();
        let none = Mods::default();
        let start = |extend, block| vec![Action::Press(AT, Press { extend, block })];
        assert_eq!(router.press(&now, LEFT, AT, none), start(false, false));
        let drag = Action::Drag {
            at: AT,
            block: false,
        };
        assert_eq!(router.motion(&now, AT, none), [drag]);
        assert_eq!(router.release(&now, LEFT, AT, none), [Action::Release(AT)]);
        assert_eq!(router.motion(&now, AT, none), []);
        assert_eq!(
            router.press(&now, LEFT, AT, mods(true, false)),
            start(true, false)
        );
        assert_eq!(
            router.press(&now, LEFT, AT, mods(false, true)),
            start(false, true)
        );
        assert_eq!(router.press(&now, MouseButton::Right, AT, none), []);
        assert_eq!(
            router.wheel(&now, 0.0, -0.5, AT, none),
            [Action::Scroll(-0.5)]
        );
    }

    #[test]
    fn a_program_gets_what_it_asked_for() {
        let now = situation(MouseReports::Drags);
        let mut router = Router::default();
        let none = Mods::default();
        let press = mouse(MouseAction::Press, Some(LEFT), 3, 2);
        assert_eq!(
            router.press(&now, LEFT, AT, none),
            [Action::ClearSelection, press]
        );
        // The same cell, then outside the grid.
        let near = Position { x: 3.9, y: 2.1 };
        assert_eq!(router.motion(&now, near, none), []);
        let outside = Position { x: -1.0, y: 99.0 };
        let motion = mouse(MouseAction::Motion, Some(LEFT), 0, 23);
        assert_eq!(router.motion(&now, outside, none), [motion]);
        let release = mouse(MouseAction::Release, Some(LEFT), 0, 23);
        assert_eq!(router.release(&now, LEFT, outside, none), [release]);
        // It did not ask for moves without a button.
        assert_eq!(router.motion(&now, AT, none), []);
        let all = situation(MouseReports::Moves);
        assert_eq!(
            router.motion(&all, AT, none),
            [mouse(MouseAction::Motion, None, 3, 2)]
        );
    }

    #[test]
    fn shift_takes_the_mouse_back_until_the_release() {
        let now = situation(MouseReports::Moves);
        let mut router = Router::default();
        let shift = mods(true, false);
        router.press(&now, LEFT, AT, shift);
        assert!(matches!(
            router.motion(&now, AT, Mods::default())[..],
            [Action::Drag { .. }]
        ));
        let released = router.release(&now, LEFT, AT, Mods::default());
        assert_eq!(released, [Action::Release(AT)]);
    }

    #[test]
    fn a_release_without_its_press_is_dropped() {
        let now = situation(MouseReports::Moves);
        let mut router = Router::default();
        assert_eq!(router.release(&now, LEFT, AT, Mods::default()), []);
        // The program left before the button went up: the server must not get the end alone.
        router.press(&now, LEFT, AT, Mods::default());
        let shell = situation(MouseReports::None);
        assert_eq!(router.motion(&shell, AT, Mods::default()), []);
        assert_eq!(router.release(&shell, LEFT, AT, Mods::default()), []);
    }

    #[test]
    fn buttons_let_go_end_where_the_pointer_was() {
        let now = situation(MouseReports::Clicks);
        let mut router = Router::default();
        let none = Mods::default();
        router.press(&now, LEFT, Position::default(), none);
        router.motion(&now, AT, none);
        let release = mouse(MouseAction::Release, Some(LEFT), 3, 2);
        assert_eq!(router.let_go(&now), [release]);
        assert!(!router.holds_button());
        assert_eq!(router.let_go(&now), []);
        let shell = situation(MouseReports::None);
        router.press(&shell, LEFT, AT, none);
        assert_eq!(router.let_go(&shell), [Action::Release(AT)]);
    }

    #[test]
    fn the_wheel_sends_whole_lines_to_a_program() {
        let now = situation(MouseReports::Clicks);
        let mut router = Router::default();
        let none = Mods::default();
        assert_eq!(router.wheel(&now, 0.0, 0.6, AT, none), []);
        assert_eq!(router.wheel(&now, 0.0, 1.6, AT, none).len(), 1 + 2);
        // Back up: the part left over does not count.
        assert_eq!(router.wheel(&now, 0.0, -0.9, AT, none), []);
        let mut pager = situation(MouseReports::None);
        pager.modes.wheel_is_arrows = true;
        let up = Action::Program(Input::Key(Key::press("arrow_up")));
        let actions = Router::default().wheel(&pager, 0.0, -1.0, AT, none);
        assert_eq!(actions, [Action::ClearSelection, up]);
    }
}
