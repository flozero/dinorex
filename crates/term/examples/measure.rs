//! Measures the terminal thread: much output, scrolling, searches, copy mode and rest.
//!
//! `cargo run --release -p dinorex-term --example measure`

use std::sync::Arc;
use std::time::{Duration, Instant};

use dinorex_term::{CursorDefaults, Frame, Row, Screen, ScrollTo, Status, Terminal, Toward};
use ghostty_vt::TerminalOptions;
use rex_client::{StreamSize, TerminalOutput};
use rustix::time::{ClockId, clock_gettime};
use tokio::sync::mpsc::{Sender, channel};

const COLUMNS: u16 = 200;
const ROWS: u16 = 60;
const MEGABYTE: usize = 1_000_000;
/// What the Rex server keeps of a terminal.
const SCROLLBACK: usize = 64 << 20;
/// The time between two looks of a display at 60 Hz.
const LOOK: Duration = Duration::from_micros(16_667);

fn main() {
    if std::env::args().nth(1).as_deref() == Some("pack") {
        pack("plain", &plain_log(90 * MEGABYTE));
        pack("colors", &colored_log(90 * MEGABYTE));
        return;
    }
    let logs = plain_log(40 * MEGABYTE);
    let colors = colored_log(40 * MEGABYTE);
    apply("40 MB, plain", &logs);
    apply("40 MB, colors", &colors);
    stream("40 MB through the thread, plain", &logs, "");
    stream("40 MB through the thread, colors", &colors, "");
    stream("the same, searching a rare text", &colors, "nothing");
    stream("the same, searching a match in each row", &colors, "took");
    stream("the same, searching e", &colors, "e");
    scroll("", &colors, "");
    scroll(" with marks", &colors, "e");
    redraw();
    search(&colors);
    copy_mode(&colors);
    rest("", "");
    rest(" with a search", "o");
    snapshot(&logs);
}

/// How much memory the history takes when it is packed, and what that costs.
fn pack(name: &str, output: &[u8]) {
    let base = memory();
    let mut screen = Screen::from_snapshot(&sent(b"")).unwrap();
    for part in output.chunks(65_536) {
        screen.write(part);
    }
    screen.frame().unwrap();
    let full = memory() - base;
    let mut steps = Vec::new();
    loop {
        let start = Instant::now();
        let more = screen.pack().unwrap();
        steps.push(start.elapsed());
        if !more {
            break;
        }
    }
    let total: Duration = steps.iter().sum();
    let count = steps.len();
    println!(
        "{name}: {full} MB, packed {} MB, {:.0} ms in {count} steps",
        memory() - base,
        milliseconds(total),
    );
    report("a step", steps);
    println!("a step with nothing to do: {:.3} ms", {
        let start = Instant::now();
        screen.pack().unwrap();
        milliseconds(start.elapsed())
    });
    let mut times = Vec::new();
    for _ in 0..300 {
        let start = Instant::now();
        screen.scroll(ScrollTo::Pages(-3.0)).unwrap();
        screen.frame().unwrap();
        times.push(start.elapsed());
    }
    report("a frame after scrolling 3 packed pages", times);
    let start = Instant::now();
    screen.write(output[..MEGABYTE].as_ref());
    println!("1 MB more: {:.1} ms", milliseconds(start.elapsed()));
    for how in ["packed", "open"] {
        if how == "packed" {
            while screen.pack().unwrap() {}
        } else {
            // It reads everything.
            screen.snapshot().unwrap();
            screen.search("nothing").unwrap();
        }
        let start = Instant::now();
        screen.resize(&size(COLUMNS - 1)).unwrap();
        println!("{how}, narrower: {:.0} ms", milliseconds(start.elapsed()));
        screen.resize(&size(COLUMNS)).unwrap();
        if how == "packed" {
            while screen.pack().unwrap() {}
        }
        let start = Instant::now();
        screen.snapshot().unwrap();
        println!("{how}, copied: {:.0} ms", milliseconds(start.elapsed()));
    }
    let start = Instant::now();
    screen.search("nothing").unwrap();
    println!("search started: {:.0} ms", milliseconds(start.elapsed()));
    let start = Instant::now();
    screen.scroll(ScrollTo::Top).unwrap();
    screen.frame().unwrap();
    println!(
        "to the top: {:.1} ms, {} MB now",
        milliseconds(start.elapsed()),
        memory() - base
    );
}

fn size(cols: u16) -> StreamSize {
    StreamSize {
        cols,
        rows: ROWS,
        cell_width_px: 10,
        cell_height_px: 20,
        owner: None,
    }
}

/// Of this process, in MB.
fn memory() -> i64 {
    let status = std::fs::read_to_string("/proc/self/statm").unwrap();
    let pages: i64 = status.split(' ').nth(1).unwrap().parse().unwrap();
    pages * 4096 / 1_000_000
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
fn stream(name: &str, output: &[u8], searched: &str) {
    let (terminal, sender) = open(b"");
    terminal.search(searched);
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
fn scroll(how: &str, output: &[u8], searched: &str) {
    let mut screen = Screen::new(COLUMNS, ROWS).unwrap();
    screen.write(output);
    screen.search(searched).unwrap();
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
        report(&format!("a frame after scrolling {name}{how}"), times);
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

/// A full scrollback, from the wish to the frame that has the answer.
fn search(output: &[u8]) {
    let (terminal, _sender) = open(output);
    let rows = terminal.frame().scroll.total;
    for text in ["nothing", "took", "e"] {
        let start = Instant::now();
        terminal.search(text);
        let frame = wait(&terminal, |frame| {
            frame
                .found
                .as_ref()
                .is_some_and(|found| &*found.text == text)
        });
        let searched = start.elapsed();
        let total = frame.found.as_ref().unwrap().total;
        let start = Instant::now();
        terminal.go_to_match(Toward::Newer);
        if total > 0 {
            wait(&terminal, |frame| {
                frame.found.as_ref().unwrap().current == Some(total)
            });
        }
        println!(
            "{text:?} in {rows} rows: {total} matches in {:.0} ms, to the oldest in {:.0} ms",
            milliseconds(searched),
            milliseconds(start.elapsed()),
        );
    }
}

fn copy_mode(output: &[u8]) {
    let (terminal, _sender) = open(output);
    let start = Instant::now();
    terminal.enter_copy_mode();
    wait(&terminal, |frame| frame.copying.is_some());
    println!(
        "copy mode with a full scrollback: {:.0} ms",
        milliseconds(start.elapsed())
    );
}

fn wait(terminal: &Terminal, done: impl Fn(&Frame) -> bool) -> Arc<Frame> {
    loop {
        let frame = terminal.frame();
        if done(&frame) {
            return frame;
        }
        std::thread::sleep(Duration::from_micros(200));
    }
}

fn rest(how: &str, searched: &str) {
    let mut terminals = Vec::new();
    for _ in 0..20 {
        let (terminal, sender) = open(b"some words");
        terminal.search(searched);
        terminals.push((terminal, sender));
    }
    std::thread::sleep(Duration::from_millis(200));
    let cpu = cpu_time();
    std::thread::sleep(Duration::from_secs(5));
    let cpu = cpu_time() - cpu;
    println!(
        "20 terminals at rest for 5 s{how}: {:.2} ms of CPU",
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

/// A terminal that already shows this output.
fn open(output: &[u8]) -> (Terminal, Sender<TerminalOutput>) {
    let (sender, receiver) = channel(64);
    let terminal = Terminal::start(receiver, |_| {}, CursorDefaults::default());
    let snapshot = TerminalOutput::Snapshot(sent(output).into());
    sender.blocking_send(snapshot).unwrap();
    wait(&terminal, |frame| frame.status == Status::Live);
    (terminal, sender)
}

/// What the server sends after this output.
fn sent(output: &[u8]) -> Vec<u8> {
    let options = TerminalOptions {
        cols: COLUMNS,
        rows: ROWS,
        ..TerminalOptions::default()
    };
    let mut full = ghostty_vt::Terminal::new(options).unwrap();
    full.set_scrollback_max_bytes(Some(SCROLLBACK)).unwrap();
    full.set_scrollback_max_lines(None).unwrap();
    full.vt_write(output);
    ghostty_vt::snapshot::encode(&full).unwrap().to_vec()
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
