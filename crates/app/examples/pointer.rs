//! A mouse for scripts/shot.sh, whose hidden compositor has none.
//!
//! `pointer 1060x650 move 100 20 down move 200 20 up wait 500`
//!
//! It keeps the mouse plugged in until it is stopped, and says "done" when the
//! moves are over.

use std::thread::sleep;
use std::time::{Duration, Instant};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_pointer::ButtonState, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Manager,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer,
};

const LEFT_BUTTON: u32 = 0x110;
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

fn number(text: &str) -> u32 {
    text.parse().expect("a number")
}
