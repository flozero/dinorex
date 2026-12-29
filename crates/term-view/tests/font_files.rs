//! Fonts of the system that come, change and go. Alone in its process: it says where they are.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Font, FontId, TextSystem, font};
use gpui_wgpu::CosmicTextSystem;

const FONTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/assets/fonts");

fn weight(text: &TextSystem, id: FontId) -> u16 {
    let table = text.font_table(id, *b"OS/2").unwrap();
    let table = ttf_parser::os2::Table::parse(&table).unwrap();
    table.weight().to_number()
}

fn bold(family: &'static str) -> Font {
    font(family).bold()
}

#[test]
fn files_of_fonts_come_change_and_go() {
    let folder = std::env::temp_dir().join(format!("dinorex-font-files-{}", std::process::id()));
    let fonts = folder.join("fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    let list = folder.join("fonts.conf");
    let dir = fonts.display();
    std::fs::write(&list, format!("<fontconfig><dir>{dir}</dir></fontconfig>")).unwrap();
    // Nothing else runs yet.
    unsafe { std::env::set_var("FONTCONFIG_FILE", &list) };
    let put = |file: &str, name: &str| {
        // As a package does: another file takes the name, with an old date.
        let new = folder.join("new");
        std::fs::copy(Path::new(FONTS).join(file), &new).unwrap();
        let file = std::fs::File::options().write(true).open(&new).unwrap();
        file.set_modified(std::time::UNIX_EPOCH).unwrap();
        std::fs::rename(new, fonts.join(name)).unwrap();
    };
    // A change and a scan at the same moment: the next scan would see it again.
    let wait = || std::thread::sleep(Duration::from_millis(50));
    let rescan = |text: &TextSystem| {
        wait();
        text.rescan_fonts()
    };

    put("inter/Inter-Regular.ttf", "a.ttf");
    wait();
    let text = TextSystem::new(Arc::new(CosmicTextSystem::new("Inter")));
    assert_eq!(text.all_font_names(), ["Inter"]);
    assert!(!rescan(&text));
    let first = text.resolve_font(&bold("Inter"));
    assert_eq!(weight(&text, first), 400);

    put("jetbrains-mono/JetBrainsMono-Regular.ttf", "b.ttf");
    assert!(rescan(&text));
    assert_eq!(text.all_font_names(), ["Inter", "JetBrains Mono"]);
    assert_eq!(
        text.resolve_font(&bold("Inter")),
        first,
        "it was loaded again"
    );
    assert!(!rescan(&text));

    put("inter/Inter-Bold.ttf", "a.ttf");
    assert!(rescan(&text));
    let second = text.resolve_font(&bold("Inter"));
    assert_eq!(weight(&text, second), 700, "the old file is still there");

    std::fs::remove_file(fonts.join("b.ttf")).unwrap();
    assert!(rescan(&text));
    assert_eq!(text.all_font_names(), ["Inter"]);
    assert!(!text.has_family(&"JetBrains Mono".into()));
    assert_eq!(text.resolve_font(&bold("Inter")), second);
    std::fs::remove_dir_all(folder).unwrap();
}
