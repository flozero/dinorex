//! A mouse for scripts/shot.sh, whose hidden compositor has none.
//!
//! `pointer 1060x650 move 100 20 down move 200 20 up wait 500 right key ctrl+shift+s shot a.png`
//!
//! `scroll 100` turns the wheel down, `right` clicks with the right button, `key` presses keys with wtype, `hold` keeps a modifier
//! down for two seconds, `type` writes a word, and `shot` takes a screenshot at that moment, for
//! animations.
//!
//! It keeps the mouse plugged in until it is stopped, and says "done" when the
//! moves are over.

use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_pointer::{Axis, AxisSource, ButtonState},
    wl_registry, wl_seat,
};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Manager,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer,
};

const LEFT_BUTTON: u32 = 0x110;
const RIGHT_BUTTON: u32 = 0x111;
/// Programs need time to see each step.
const STEP: Duration = Duration::from_millis(60);

struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State: ignore wl_seat::WlSeat);
delegate_noop!(State: Manager);
delegate_noop!(State: Pointer);

fn main() {
    let mut args = std::env::args().skip(1);
    let size = args.next().expect("the size of the screen");
    let (width, height) = size.split_once('x').expect("a size such as 1060x650");
    let (width, height) = (number(width), number(height));

    let connection = Connection::connect_to_env().expect("a Wayland compositor");
    let (globals, mut queue) = registry_queue_init::<State>(&connection).expect("the globals");
    let handle = queue.handle();
    let manager: Manager = globals.bind(&handle, 1..=1, ()).expect("virtual pointers");
    let pointer = manager.create_virtual_pointer(None, &handle, ());

    let start = Instant::now();
    while let Some(step) = args.next() {
        let time = start.elapsed().as_millis() as u32;
        match step.as_str() {
            "move" => {
                let x = number(&args.next().expect("x"));
                let y = number(&args.next().expect("y"));
                pointer.motion_absolute(time, x, y, width, height);
            }
            "down" => pointer.button(time, LEFT_BUTTON, ButtonState::Pressed),
            "up" => pointer.button(time, LEFT_BUTTON, ButtonState::Released),
            "scroll" => {
                let points = args.next().expect("how far to scroll");
                let points = points.parse().expect("a number of points");
                pointer.axis_source(AxisSource::Finger);
                pointer.axis(time, Axis::VerticalScroll, points);
            }
            "right" => {
                pointer.button(time, RIGHT_BUTTON, ButtonState::Pressed);
                pointer.frame();
                pointer.button(time, RIGHT_BUTTON, ButtonState::Released);
            }
            "key" => run("wtype", &key_arguments(&args.next().expect("keys"))),
            "hold" => {
                // Two seconds, while the next steps click.
                let names = args.next().expect("modifiers");
                std::thread::spawn(move || run("wtype", &hold_arguments(&names)));
            }
            "type" => run("wtype", &[args.next().expect("a word")]),
            "shot" => run("grim", &[args.next().expect("a file")]),
            "wait" => {
                let pause = number(&args.next().expect("milliseconds"));
                sleep(Duration::from_millis(pause.into()));
            }
            _ => panic!("unknown step {step}"),
        }
        pointer.frame();
        queue.roundtrip(&mut State).expect("the compositor");
        sleep(STEP);
    }
    println!("done");
    loop {
        std::thread::park();
    }
}

fn run(program: &str, arguments: &[String]) {
    let status = Command::new(program).args(arguments).status();
    assert!(
        status.is_ok_and(|status| status.success()),
        "{program} failed"
    );
}

/// `ctrl+shift+s` is `-M ctrl -M shift -k s -m shift -m ctrl`.
fn key_arguments(keys: &str) -> Vec<String> {
    let mut modifiers: Vec<&str> = keys.split('+').collect();
    let key = modifiers.pop().expect("a key");
    let press = modifiers.iter().flat_map(|name| ["-M", name]);
    let release = modifiers.iter().rev().flat_map(|name| ["-m", name]);
    let arguments = press.chain(["-k", key]).chain(release);
    arguments.map(str::to_owned).collect()
}

fn hold_arguments(names: &str) -> Vec<String> {
    let press = names.split('+').flat_map(|name| ["-M", name]);
    let release = names.split('+').flat_map(|name| ["-m", name]);
    let arguments = press.chain(["-s", "2000"]).chain(release);
    arguments.map(str::to_owned).collect()
}

fn number(text: &str) -> u32 {
    text.parse().expect("a number")
}
