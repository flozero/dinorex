//! The controls as the user has them: with the keyboard and the mouse.

use super::*;
use crate::{Settings, init};
use gpui::{
    AppContext, Context, IntoElement, KeyUpEvent, Keystroke, Modifiers, MouseButton, ParentElement,
    Render, Styled, TestAppContext, VisualTestContext, div, point,
};
use gpui_base::Root;

/// One control of each kind at the top left, and what they last said.
#[derive(Default)]
struct Page {
    on: bool,
    part: usize,
    choice: usize,
    tried: Vec<Option<usize>>,
    share: f32,
    /// Some of the choices are gone.
    has_less: bool,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let names = ["Nord", "Dracula", "Night Owl"];
        let names = names.into_iter().take(if self.has_less { 1 } else { 3 });
        let view = cx.entity();
        let set = move |change: fn(&mut Page, f32), value: f32, cx: &mut App| {
            view.update(cx, |page, cx| {
                change(page, value);
                cx.notify();
            });
        };
        let (on, part, choice, share) = (set.clone(), set.clone(), set.clone(), set);
        let tried = cx.listener(|page, row: &Option<usize>, _, _| page.tried.push(*row));
        div()
            .size_full()
            .child(
                slider("slider", self.share, 0. ..=1., 0.1).on_change(move |value, _, cx| {
                    share(|page, value| page.share = value, value, cx)
                }),
            )
            .child(switch("switch", self.on).on_change(move |value, _, cx| {
                on(|page, value| page.on = value == 1., f32::from(value), cx)
            }))
            .child(
                segmented("parts", ["A", "B", "C"], self.part).on_change(move |index, _, cx| {
                    part(|page, value| page.part = value as usize, index as f32, cx)
                }),
            )
            .child(
                menu_button("menu", names, Some(self.choice))
                    .on_change(move |index, _, cx| {
                        choice(|page, value| page.choice = value as usize, index as f32, cx)
                    })
                    .on_try(move |row, window, cx| tried(&row, window, cx)),
            )
    }
}

fn open(cx: &mut TestAppContext) -> (gpui::Entity<Page>, &mut VisualTestContext) {
    cx.update(|cx| init(Settings::default(), cx));
    let mut page = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|_| Page::default());
        page = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.run_until_parked();
    (page.expect("a page"), cx)
}

/// Buttons act when the key goes up, which `simulate_keystrokes` leaves out.
fn press(keys: &'static str, cx: &mut VisualTestContext) {
    for key in keys.split(' ') {
        let keystroke = Keystroke::parse(key).expect("a key");
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent { keystroke });
    }
}

#[gpui::test]
fn the_keyboard_uses_every_control(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    press("tab right right", cx);
    press("tab space", cx);
    press("tab right right right left", cx);
    page.read_with(cx, |page, _| {
        assert!((page.share - 0.2).abs() < 0.001, "{}", page.share);
        assert!(page.on);
        assert_eq!(page.part, 1);
    });
}

#[gpui::test]
fn a_menu_tries_then_chooses_or_goes_back(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    press("tab tab tab tab down down escape", cx);
    page.update(cx, |page, _| {
        assert_eq!(std::mem::take(&mut page.tried), [Some(1), None]);
        assert_eq!(page.choice, 0);
    });
    press("enter n enter", cx);
    page.read_with(cx, |page, _| {
        assert_eq!(page.tried, [Some(2), None]);
        assert_eq!(page.choice, 2);
    });
}

#[gpui::test]
fn a_choice_goes_away_while_the_menu_is_open(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    press("tab tab tab tab down down down", cx);
    page.update(cx, |page, cx| {
        page.has_less = true;
        cx.notify();
    });
    cx.run_until_parked();
    page.update(cx, |page, _| page.choice = 9);
    press("enter", cx);
    page.read_with(cx, |page, _| assert_eq!(page.choice, 0));
}

#[gpui::test]
fn the_mouse_drags_a_slider(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    let none = Modifiers::default();
    // The line goes from 8 to 152.
    cx.simulate_click(point(px(80.), px(9.)), none);
    page.read_with(cx, |page, _| assert!((page.share - 0.5).abs() < 0.001));
    cx.simulate_mouse_down(point(px(80.), px(9.)), MouseButton::Left, none);
    for x in [100., 130., 300.] {
        cx.simulate_mouse_move(point(px(x), px(9.)), MouseButton::Left, none);
    }
    cx.simulate_mouse_up(point(px(300.), px(9.)), MouseButton::Left, none);
    page.read_with(cx, |page, _| assert!((page.share - 1.).abs() < 0.001));
}

#[gpui::test]
fn the_mouse_drags_a_number(cx: &mut TestAppContext) {
    struct Number(gpui::Entity<NumberField>, Vec<f64>);
    impl Render for Number {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.0.clone())
        }
    }
    cx.update(|cx| init(Settings::default(), cx));
    let range = crate::settings::list::Range {
        min: 6.,
        max: 20.,
        step: 1.,
        unit: "pt",
    };
    let (root, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let field = cx.new(|cx| NumberField::new(12., range, window, cx));
            cx.subscribe(&field, |this: &mut Number, _, NumberChanged(value), _| {
                this.1.push(*value)
            })
            .detach();
            Number(field, Vec::new())
        });
        Root::new(view, window, cx)
    });
    let view = root.read_with(cx, |root, _| root.view().clone());
    let view = view.downcast::<Number>().unwrap();
    let at = |y: f32| point(px(76.), px(y));
    let none = Modifiers::default();
    cx.simulate_mouse_down(at(5.), MouseButton::Left, none);
    // Out of the buttons, and of the window.
    for y in [4., -8., -200., 1.] {
        cx.simulate_mouse_move(at(y), MouseButton::Left, none);
    }
    cx.simulate_mouse_up(at(1.), MouseButton::Left, none);
    cx.simulate_mouse_move(at(90.), None, none);
    let told = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.1.clone());
    assert_eq!(told(cx), [15., 20., 13.]);
    cx.simulate_click(at(5.), none);
    assert_eq!(told(cx).last(), Some(&14.));
}
