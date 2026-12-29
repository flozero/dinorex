use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::*;

/// Sends one red pixel and shows it on 4 columns and 2 rows.
const RED: &str = "\x1b_Ga=T,f=32,s=1,v=1,i=7,c=4,r=2,q=2;/wAA/w==\x1b\\";

fn images(screen: &mut Screen) -> Arc<[Image]> {
    screen.frame().unwrap().images
}

#[test]
fn an_image_is_ready_to_draw() {
    let mut screen = screen(&format!("\r\n  {RED}"));
    let images = images(&mut screen);
    let bounds = ImageBounds {
        x: 2.0,
        y: 1.0,
        width: 4.0,
        height: 2.0,
    };
    assert_eq!(
        (images.len(), images[0].id, images[0].bounds),
        (1, 7, bounds)
    );
    assert_eq!(images[0].pixels.rgba, [255, 0, 0, 255]);
    let source = SourceRect {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
    };
    assert_eq!(
        (images[0].layer, images[0].source),
        (ImageLayer::AboveText, source)
    );
}

#[test]
fn an_image_scrolls_with_the_text_and_keeps_its_pixels() {
    let mut screen = screen(RED);
    let before = images(&mut screen);
    screen.write(b"\x1b[5;1H\r\n");
    let after = images(&mut screen);
    assert_eq!(after[0].bounds.y, -1.0);
    assert!(Arc::ptr_eq(&before[0].pixels, &after[0].pixels));
    // The program sends other pixels under the same number.
    screen.write(b"\x1b_Ga=T,f=32,s=1,v=1,i=7,c=4,r=2,q=2;AAD//w==\x1b\\");
    let other = images(&mut screen);
    assert_ne!(other[0].pixels.generation, after[0].pixels.generation);
    assert_eq!(other[0].pixels.rgba, [0, 0, 255, 255]);
    screen.write(b"\x1b_Ga=d,q=2\x1b\\");
    assert_eq!(images(&mut screen).len(), 0);
}

#[test]
fn images_come_in_drawing_order() {
    let show = |id, z| format!("\x1b[H\x1b_Ga=T,f=24,s=1,v=1,i={id},c=1,r=1,z={z},q=2;/wAA\x1b\\");
    let mut screen = screen(&(show(1, 5) + &show(2, -1) + &show(3, 0) + &show(4, i32::MIN)));
    let images = images(&mut screen);
    let mut ids = Vec::new();
    for image in images.iter() {
        ids.push(image.id);
        assert_eq!(image.pixels.rgba, [255, 0, 0, 255]);
    }
    assert_eq!(ids, [4, 2, 3, 1]);
    assert_eq!(images[0].layer, ImageLayer::BelowBackground);
    assert_eq!(images[1].layer, ImageLayer::BelowText);
}

#[test]
fn placeholders_draw_the_image_and_no_text() {
    // Image 7 on two columns and one row, drawn by the characters of the row.
    let output = "\x1b_Ga=T,U=1,f=32,s=1,v=1,i=7,c=2,r=1,q=2;/wAA/w==\x1b\\\
                  a\x1b[38;5;7m\u{10eeee}\u{305}\u{305}\u{10eeee}\u{305}\u{30d}\x1b[0mb";
    let frame = screen(output).frame().unwrap();
    assert_eq!(texts(&frame)[0], "a  b");
    assert_eq!((frame.images.len(), frame.images[0].id), (1, 7));
    let bounds = frame.images[0].bounds;
    assert!(
        bounds.x >= 1.0 && bounds.x + bounds.width <= 3.0,
        "{bounds:?}"
    );
}

#[test]
fn an_animation_moves_with_the_clock() {
    let mut screen = screen(RED);
    // A second frame, blue, then play without end: 100 ms each.
    screen.write(
        b"\x1b_Ga=f,f=32,s=1,v=1,i=7,z=100,q=2;AAD//w==\x1b\\\
          \x1b_Ga=a,i=7,r=1,z=100,q=2\x1b\\\x1b_Ga=a,i=7,s=3,v=1,q=2\x1b\\",
    );
    let mut now = Duration::from_millis(1000);
    let mut colors = Vec::new();
    for _ in 0..4 {
        let next = screen.animate(now).unwrap().expect("another frame");
        colors.push(images(&mut screen)[0].pixels.rgba[0]);
        assert!(next > now && next <= now + Duration::from_millis(100));
        now = next;
    }
    assert!(
        colors == [255, 0, 255, 0] || colors == [0, 255, 0, 255],
        "{colors:?}"
    );
}

#[test]
fn images_survive_a_snapshot() {
    let mut screen = screen(&format!("  {RED}\x1b[3;1H"));
    let before = images(&mut screen);
    screen.write(count(1, 20).as_bytes());
    let snapshot = screen.snapshot().unwrap();
    let mut copy = Screen::from_snapshot(&snapshot).unwrap();
    assert_eq!(images(&mut copy).len(), 0);
    copy.scroll(ScrollTo::Top).unwrap();
    let after = images(&mut copy);
    assert_eq!(after[0].bounds, before[0].bounds);
    assert_eq!(after[0].pixels.rgba, before[0].pixels.rgba);
}

#[test]
fn png_images_are_decoded() {
    // One red pixel.
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";
    let mut screen = screen(&format!("\x1b_Ga=T,f=100,i=7,q=2;{png}\x1b\\"));
    assert_eq!(images(&mut screen)[0].pixels.rgba, [255, 0, 0, 255]);
}
