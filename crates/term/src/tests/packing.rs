//! A packed history is the same one.

use super::*;
use crate::{Found, ScrollTo};

/// Colors, wide letters, marks and links, on more pages than one.
fn history(lines: u32) -> String {
    let mut text = String::new();
    for line in 0..lines {
        let color = line % 256;
        text += &format!("\x1b[38;5;{color}m{line} \x1b[1m漢é\x1b[0m e\u{301}");
        text += &format!("\x1b]8;;https://a.b/{line}\x1b\\link\x1b]8;;\x1b\\\r\n");
    }
    text
}

fn pack(screen: &mut Screen) {
    let mut steps = 0;
    while screen.pack().unwrap() {
        steps += 1;
        assert!(steps < 10_000, "it never ends");
    }
}

fn found(screen: &mut Screen) -> Option<Found> {
    screen.search("99").unwrap();
    screen.frame().unwrap().found
}

#[test]
fn packing_changes_nothing() {
    let mut plain = screen(&history(4_000));
    let mut packed = screen(&history(4_000));
    pack(&mut packed);
    let used = |screen: &Screen| screen.terminal.compression_activity().unwrap();
    let before = used(&packed);
    pack(&mut packed);
    assert_eq!(used(&packed), before, "nothing was left to do");
    for turn in 0..3 {
        // Again after it was opened, written to, and made narrower.
        for (index, row) in [0., 700., 1999.5].into_iter().enumerate() {
            for screen in [&mut plain, &mut packed] {
                screen.scroll(ScrollTo::Row(row)).unwrap();
            }
            let shown = packed.frame().unwrap();
            assert_eq!(shown, plain.frame().unwrap(), "{turn} {index}");
            pack(&mut packed);
            assert_eq!(packed.frame().unwrap(), shown);
        }
        assert_eq!(found(&mut packed), found(&mut plain));
        pack(&mut packed);
        assert_eq!(packed.snapshot().unwrap(), plain.snapshot().unwrap());
        for screen in [&mut plain, &mut packed] {
            screen.select_all().unwrap();
        }
        pack(&mut packed);
        assert_eq!(
            packed.selected_text().unwrap(),
            plain.selected_text().unwrap()
        );
        for screen in [&mut plain, &mut packed] {
            screen.resize(&size(17 - turn, 5)).unwrap();
            screen.write(history(50).as_bytes());
        }
    }
}
