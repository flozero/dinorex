use dinorex_term::Frame;

use crate::run;

const RED: [u8; 4] = [255, 0, 0, 255];

fn has_red_image(frame: &Frame) -> bool {
    let image = frame.images.first();
    image.is_some_and(|image| image.pixels.rgba.starts_with(&RED))
}

#[test]
#[ignore = "needs rex"]
fn an_image_arrives_live_and_in_a_snapshot() {
    let mut setup = run(
        r"sleep 0.5; printf '\033_Ga=T,f=32,s=1,v=1,i=7,c=4,r=2,q=2;/wAA/w==\033\\ready'; exec cat",
    );
    let live = setup.wait("the image", has_red_image);
    setup.open_again();
    let restored = setup.wait("the image again", has_red_image);
    assert_eq!(live.images[0].bounds, restored.images[0].bounds);
}

#[test]
#[ignore = "needs rex"]
fn an_animation_plays_after_a_snapshot() {
    let mut setup = run(concat!(
        r"printf '\033_Ga=T,f=32,s=1,v=1,i=7,q=2;/wAA/w==\033\\",
        r"\033_Ga=f,f=32,s=1,v=1,i=7,z=50,q=2;AAD//w==\033\\",
        r"\033_Ga=a,i=7,r=1,z=50,q=2\033\\\033_Ga=a,i=7,s=3,v=1,q=2\033\\ready'; exec cat",
    ));
    for _ in 0..2 {
        for _ in 0..2 {
            setup.wait("red", has_red_image);
            setup.wait("blue", |frame| {
                !frame.images.is_empty() && !has_red_image(frame)
            });
        }
        setup.open_again();
    }
}

/// The program gives the name of a file: the server puts the file itself in the output.
#[test]
#[ignore = "needs rex"]
fn an_image_in_a_png_file_arrives() {
    let mut setup = run(concat!(
        "echo iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
        " | base64 -d > $HOME/red.png; name=$(printf %s $HOME/red.png | base64 -w0); sleep 0.5; ",
        r"printf '\033_Ga=T,t=f,f=100,i=7,q=2;%s\033\\' $name; exec cat",
    ));
    setup.wait("the image", has_red_image);
    setup.open_again();
    setup.wait("the image again", has_red_image);
}

/// 3 images of 4 MB. The decoder of ghostty-vt keeps 10 MB of images, and has no option for it.
/// When this test fails, ghostty-vt got better.
#[test]
#[ignore = "needs rex"]
fn a_snapshot_loses_images_past_10_mb() {
    let script = concat!(
        r"head -c 4000000 /dev/zero | base64 -w0 | fold -w 4096 > $HOME/pixels; ",
        r"for i in 1 2 3; do printf '\033[%d;1H\033_Ga=T,f=32,s=1000,v=1000,i=%d,c=2,r=1,q=2,m=1;\033\\' $i $i; ",
        r#"while read -r part || [ -n "$part" ]; do printf '\033_Gm=1;%s\033\\' "$part"; done < $HOME/pixels; "#,
        r"printf '\033_Gm=0;\033\\'; done; printf ready; exec cat",
    );
    let mut setup = run(script);
    let live = setup.wait_text("ready");
    setup.open_again();
    let restored = setup.wait_text("ready");
    println!(
        "live {}, restored {}",
        live.images.len(),
        restored.images.len()
    );
    assert_eq!(live.images.len(), 3);
}
