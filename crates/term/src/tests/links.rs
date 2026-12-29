use super::*;
use crate::*;

fn link_at(screen: &Screen, x: f64, y: f64) -> Option<Link> {
    screen.spot(Position { x, y }).unwrap()?.link(None)
}

fn span(row: i32, columns: std::ops::Range<u16>) -> Span {
    Span { row, columns }
}

#[test]
fn an_address_is_whole_over_wrapped_rows() {
    let mut screen = screen("see https://example.com/a/long/path now");
    let expected = Link {
        target: Target::Address("https://example.com/a/long/path".into()),
        text: "https://example.com/a/long/path".into(),
        spans: vec![span(0, 4..20), span(1, 0..15)],
    };
    for (x, y) in [(5.0, 0.5), (19.9, 0.5), (3.0, 1.5)] {
        assert_eq!(link_at(&screen, x, y).as_ref(), Some(&expected));
    }
    assert_eq!(link_at(&screen, 1.0, 0.5), None);
    assert_eq!(link_at(&screen, 16.5, 1.5), None);
    assert_eq!(link_at(&screen, 25.0, 0.5), None);
    // Its start is above the view.
    screen.write(b"\r\n1\r\n2\r\n3\r\n4");
    let link = link_at(&screen, 3.0, 0.5).unwrap();
    assert_eq!(link.spans, [span(-1, 4..20), span(0, 0..15)]);
}

#[test]
fn a_program_marks_links_over_several_rows() {
    let open = "\x1b]8;;https://example.com/x\x1b\\";
    let close = "\x1b]8;;\x1b\\";
    let screen = screen(&format!("a {open}first{close}\r\n  {open}second{close} b"));
    let link = link_at(&screen, 3.5, 1.5).unwrap();
    assert_eq!(link.target, Target::Address("https://example.com/x".into()));
    assert_eq!(link.text, "firstsecond");
    assert_eq!(link.spans, [span(0, 2..7), span(1, 2..8)]);
    assert!(!link.is_misleading());
    assert_eq!(link_at(&screen, 0.5, 0.5), None);
}

#[test]
fn a_text_that_lies_is_seen() {
    let screen = screen("\x1b]8;;https://evil.org\x1b\\example.com\x1b]8;;\x1b\\");
    assert!(link_at(&screen, 1.0, 0.5).unwrap().is_misleading());
}

#[test]
fn files_need_a_folder_of_this_machine() {
    let mut screen = screen("cat Cargo.toml:3\r\n\x1b]8;;file:///tmp\x1b\\there\x1b]8;;\x1b\\");
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let spot = screen.spot(Position { x: 6.0, y: 0.5 }).unwrap().unwrap();
    assert_eq!(spot.link(None), None);
    let link = spot.link(Some(&Files::here(folder))).unwrap();
    let file = |path: std::path::PathBuf, line| Target::File {
        path,
        line,
        column: None,
    };
    assert_eq!(link.target, file(folder.join("Cargo.toml"), Some(3)));
    assert_eq!(link.spans, [span(0, 4..16)]);
    let spot = screen.spot(Position { x: 1.0, y: 1.5 }).unwrap().unwrap();
    assert_eq!(spot.link(None), None);
    assert_eq!(
        spot.link(Some(&Files::here(folder))).unwrap().target,
        file("/tmp".into(), None)
    );
    screen.write(b"\r\n");
}

#[test]
fn wide_characters_keep_the_columns_right() {
    let screen = screen("\u{6587}\u{ff1a}https://a.b\u{3002}");
    let link = link_at(&screen, 6.0, 0.5).unwrap();
    assert_eq!(link.spans, [span(0, 4..15)]);
}

/// The link on the first cell, for a shell in `/`.
fn first_link(text: &str) -> Option<Link> {
    let spot = screen(text).spot(Position { x: 0.5, y: 0.5 }).unwrap()?;
    spot.link(Some(&Files::here(std::path::Path::new("/"))))
}

fn marked(address: &str) -> String {
    format!("\x1b]8;;{address}\x1b\\here\x1b]8;;\x1b\\")
}

#[test]
fn a_file_of_another_machine_is_never_a_link() {
    for address in ["file://evil/tmp", "FILE://evil/tmp"] {
        for text in [address.to_owned(), marked(address)] {
            assert_eq!(first_link(&text), None, "{text:?}");
        }
    }
}

#[test]
fn a_file_address_of_this_machine_is_a_file() {
    for address in ["file:///tmp", "FILE://localhost/tmp"] {
        for text in [address.to_owned(), marked(address)] {
            let link = first_link(&text).unwrap();
            let expected = Target::File {
                path: "/tmp".into(),
                line: None,
                column: None,
            };
            assert_eq!(link.target, expected, "{text:?}");
            assert!(!link.is_misleading(), "{text:?}");
        }
        // The program shows another machine.
        assert_eq!(link_at(&screen(address), 0.5, 0.5), None);
    }
}

#[test]
fn a_link_says_whether_it_opens_an_app() {
    for address in ["https://a.b", "HTTP://a.b", "mailto:me@a.b", "rex://tab/1"] {
        for text in [address.to_owned(), marked(address)] {
            let target = first_link(&text).unwrap().target;
            assert_eq!(target, Target::Address(address.into()), "{text:?}");
        }
    }
    for address in ["ssh://a.b", "VSCode://a/b"] {
        for text in [address.to_owned(), marked(address)] {
            let target = first_link(&text).unwrap().target;
            assert_eq!(target, Target::App(address.into()), "{text:?}");
        }
    }
    let target = first_link(&marked("steam:x")).unwrap().target;
    assert_eq!(target.app_scheme().as_deref(), Some("steam"));
    for address in [
        "javascript:alert(1)",
        "data:text/html,x",
        "ssh:",
        "a b:c",
        "a",
    ] {
        for text in [address.to_owned(), marked(address)] {
            assert_eq!(first_link(&text), None, "{text:?}");
        }
    }
}

#[test]
fn the_address_for_an_app_hides_nothing() {
    let address = |address: &str| first_link(&marked(address)).unwrap().target;
    let app = |address: &str| Target::App(address.into());
    assert_eq!(address("ssh://a\u{202e}b.c"), app("ssh://a%E2%80%AEb.c"));
    assert_eq!(address("sSh://a -x\u{200b}"), app("sSh://a%20-x%E2%80%8B"));
    assert_eq!(address("SSH://a.b").app_scheme().as_deref(), Some("ssh"));
}

#[test]
fn every_link_on_screen_is_found_once() {
    let link = marked("https://a.b/two").replace("here", "tw\r\no");
    let screen = screen(&format!(
        "1 https://a.b/long/address.html\r\n{link} notes.md, gone.md"
    ));
    let files = Files {
        folder: std::path::Path::new("/there"),
        home: None,
        host: "there".into(),
        exists: &|path| path == std::path::Path::new("/there/notes.md"),
    };
    let mut found = Vec::new();
    for spot in screen.spots().unwrap() {
        for link in spot.links(Some(&files)) {
            found.push(link.target);
        }
    }
    let address = |address: &str| Target::Address(address.into());
    let expected = [
        address("https://a.b/long/address.html"),
        address("https://a.b/two"),
        Target::File {
            path: "/there/notes.md".into(),
            line: None,
            column: None,
        },
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_file_address_can_be_of_another_machine() {
    let files = Files {
        folder: std::path::Path::new("/"),
        home: None,
        host: "there".into(),
        exists: &|_| false,
    };
    let screen = screen(&marked("file://there/tmp"));
    let spot = screen.spot(Position { x: 0.5, y: 0.5 }).unwrap().unwrap();
    let link = spot.link(Some(&files)).unwrap();
    assert!(
        matches!(link.target, Target::File { path, .. } if path == std::path::Path::new("/tmp"))
    );
}
