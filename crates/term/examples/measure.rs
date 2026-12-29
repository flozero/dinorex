//! Measures the terminal thread: much output, scrolling, and rest.
//!
//! `cargo run --release -p dinorex-term --example measure`

use std::sync::Arc;
use std::time::{Duration, Instant};

use dinorex_term::{CursorDefaults, Frame, Row, Screen, ScrollTo, Status, Terminal};
use rex_client::TerminalOutput;
use rustix::time::{ClockId, clock_gettime};
use tokio::sync::mpsc::{Sender, channel};

const COLUMNS: u16 = 200;
const ROWS: u16 = 60;
const MEGABYTE: usize = 1_000_000;
/// The time between two looks of a display at 60 Hz.
const LOOK: Duration = Duration::from_micros(16_667);

fn main() {
    let logs = plain_log(40 * MEGABYTE);
    let colors = colored_log(40 * MEGABYTE);
    apply("40 MB, plain", &logs);
    apply("40 MB, colors", &colors);
    stream("40 MB through the thread, plain", &logs);
    stream("40 MB through the thread, colors", &colors);
    scroll(&colors);
    redraw();
    rest();
    snapshot(&logs);
}

/// Ghostty alone, without frames.
fn apply(name: &str, output: &[u8]) {
    let mut screen = Screen::new(COLUMNS, ROWS).unwrap();
    let start = Instant::now();
    for part in output.chunks(65_536) {
        screen.write(part);
    }
    println!("{name}: {:.0} ms", milliseconds(start.elapsed()));
}

/// The way of the app: a stream, a thread, and a display that looks 60 times per second.
fn stream(name: &str, output: &[u8]) {
    let (terminal, sender) = open();
    let mut parts = Vec::new();
    for part in output.chunks(65_536) {
        parts.push(TerminalOutput::Bytes(part.to_vec().into()));
    }
    let cpu = cpu_time();
    let start = Instant::now();
    let writer = std::thread::spawn(move || {
        for part in parts {
            sender.blocking_send(part).unwrap();
        }
        let end = TerminalOutput::Exited { code: 0 };
        sender.blocking_send(end).unwrap();
        sender
    });
    let mut looks = 0;
    let mut fresh = 0;
    let mut before = terminal.frame();
    while before.status != Status::Exited(0) {
        std::thread::sleep(LOOK);
        let frame = terminal.frame();
        looks += 1;
        fresh += u32::from(!Arc::ptr_eq(&frame, &before));
        before = frame;
    }
    let elapsed = start.elapsed();
    let cpu = cpu_time() - cpu;
    writer.join().unwrap();
    println!(
        "{name}: {:.0} ms, {:.0} ms of CPU, {fresh} new frames for {looks} looks",
        milliseconds(elapsed),
        milliseconds(cpu),
    );
}

/// Every step of the scrollback gives other rows.
fn scroll(output: &[u8]) {
    let mut screen = Screen::new(COLUMNS, ROWS).unwrap();
    screen.write(output);
    screen.frame().unwrap();
    for (name, lines) in [("3.3 rows", -3.3), ("a page", -60.0)] {
        let mut times = Vec::new();
        for _ in 0..300 {
            let start = Instant::now();
            screen.scroll(ScrollTo::Lines(lines)).unwrap();
            let frame = screen.frame().unwrap();
            times.push(start.elapsed());
            if frame.scroll.top == 0.0 {
                screen.scroll(ScrollTo::Bottom).unwrap();
            }
        }
        report(&format!("a frame after scrolling {name}"), times);
    }
}

/// A program that draws the whole screen again, with other colors, for each frame.
fn redraw() {
    let mut screen = Screen::new(COLUMNS, ROWS).unwrap();
    let mut times = Vec::new();
    for turn in 0..300 {
        let output = painted_screen(turn);
        let start = Instant::now();
        screen.write(output.as_bytes());
        let frame = screen.frame().unwrap();
        times.push(start.elapsed());
        assert_eq!(new_rows(&frame), usize::from(ROWS));
    }
    report("a frame with every row new, a color for each cell", times);

    let mut times = Vec::new();
    for turn in 0..300 {
        let start = Instant::now();
        screen.write(format!("\x1b[30;1H{turn}").as_bytes());
        screen.frame().unwrap();
        times.push(start.elapsed());
    }
    report("a frame with one row new", times);
}

/// The rows that nobody else holds: they were made for this frame.
fn new_rows(frame: &Frame) -> usize {
    let mut count = 0;
    for line in &frame.lines {
        // The painter and this frame.
        let row: &Arc<Row> = &line.row;
        count += usize::from(Arc::strong_count(row) == 2);
    }
    count
}

fn rest() {
    let mut terminals = Vec::new();
    for _ in 0..20 {
        terminals.push(open());
    }
    std::thread::sleep(Duration::from_millis(200));
    let cpu = cpu_time();
    std::thread::sleep(Duration::from_secs(5));
    let cpu = cpu_time() - cpu;
    println!(
        "20 terminals at rest for 5 s: {:.2} ms of CPU",
        milliseconds(cpu)
    );
}

fn snapshot(output: &[u8]) {
    let mut screen = Screen::new(COLUMNS, ROWS).unwrap();
    screen.write(output);
    let snapshot = screen.snapshot().unwrap();
    let start = Instant::now();
    Screen::from_snapshot(&snapshot).unwrap().frame().unwrap();
    println!(
        "a snapshot of {:.1} MB to its first frame: {:.1} ms",
        snapshot.len() as f64 / MEGABYTE as f64,
        milliseconds(start.elapsed())
    );
}

fn open() -> (Terminal, Sender<TerminalOutput>) {
    let (sender, receiver) = channel(64);
    let terminal = Terminal::start(receiver, |_| {}, CursorDefaults::default());
    let snapshot = Screen::new(COLUMNS, ROWS).unwrap().snapshot().unwrap();
    let snapshot = TerminalOutput::Snapshot(snapshot.into());
    sender.blocking_send(snapshot).unwrap();
    (terminal, sender)
}

fn plain_log(size: usize) -> Vec<u8> {
    let mut log = Vec::new();
    let mut number = 0;
    while log.len() < size {
        number += 1;
        let line = format!("{number:>8} the server took a request and gave an answer in time\r\n");
        log.extend(line.as_bytes());
    }
    log
}

fn colored_log(size: usize) -> Vec<u8> {
    let mut log = Vec::new();
    let mut number = 0;
    while log.len() < size {
        number += 1;
        let color = 31 + number % 6;
        let line = format!(
            "\x1b[2m{number:>8}\x1b[0m \x1b[1;{color}mINFO\x1b[0m crate::module \x1b[4mhttps://example.com/{number}\x1b[0m took \x1b[38;5;{color}m{number} ms\x1b[0m\r\n"
        );
        log.extend(line.as_bytes());
    }
    log
}

fn painted_screen(turn: u32) -> String {
    let mut output = String::from("\x1b[H");
    for row in 0..u32::from(ROWS) {
        output += &format!("\x1b[{};1H", row + 1);
        for column in 0..u32::from(COLUMNS) {
            let red = (turn + column) % 256;
            let green = (turn + row) % 256;
            output += &format!("\x1b[38;2;{red};{green};99mx");
        }
    }
    output
}

fn report(name: &str, mut times: Vec<Duration>) {
    times.sort();
    let middle = times[times.len() / 2];
    let slow = times[times.len() * 99 / 100];
    println!(
        "{name}: {:.2} ms, {:.2} ms for the slowest 1%",
        milliseconds(middle),
        milliseconds(slow)
    );
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

/// What this process used, all threads together.
fn cpu_time() -> Duration {
    let time = clock_gettime(ClockId::ProcessCPUTime);
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}
