use super::*;

fn found(items: &[Item], typed: &str) -> Vec<String> {
    let mut search = Search::new(&[Section::new(items.to_vec())]);
    let places = search.find(typed);
    let titles = places.into_iter().map(|(_, index)| &items[index].title);
    titles.map(|title| title.to_string()).collect()
}

fn titles(titles: &[&'static str]) -> Vec<Item> {
    let items = titles.iter().map(|title| Item::new(*title, *title));
    items.collect()
}

/// The marked letters of the title, each run between brackets.
fn marked(item: Item, typed: &str) -> String {
    let mut search = Search::new(&[Section::new(vec![item.clone()])]);
    search.find(typed);
    let mut text = item.title.to_string();
    for range in search.marks((0, 0), &item).title.into_iter().rev() {
        text.insert(range.end, ']');
        text.insert(range.start, '[');
    }
    text
}

#[test]
fn without_text_everything_keeps_its_order() {
    let items = titles(&["Zoom", "A long title", "Close"]);
    assert_eq!(found(&items, " "), ["Zoom", "A long title", "Close"]);
}

#[test]
fn words_match_in_any_order() {
    let items = titles(&["Move Tab Left", "Rename Session", "Close Tab"]);
    assert_eq!(found(&items, "tab move"), ["Move Tab Left"]);
    assert_eq!(found(&items, "left mov"), ["Move Tab Left"]);
    assert!(found(&items, "tab nothing").is_empty());
}

#[test]
fn between_equals_the_one_that_can_run_is_first() {
    let mut items = titles(&["Close Tab", "Close Other Panes"]);
    items[0].disabled = Some("Nothing is open.".into());
    assert_eq!(found(&items, "close")[0], "Close Other Panes");
}

#[test]
fn the_best_match_is_first() {
    let items = titles(&["Unsplit Everything", "Show Plain Titles", "Split Right"]);
    let split = found(&items, "split");
    assert_eq!(split[..2], ["Split Right", "Unsplit Everything"]);
    let items = titles(&["Move Tab to New Window", "New Tab"]);
    assert_eq!(found(&items, "new tab")[0], "New Tab");
    let items = titles(&["Balance Splits", "Split Pane Right"]);
    assert_eq!(found(&items, "split")[0], "Split Pane Right");
    let items = titles(&["Choose Names", "Close Now", "Change Session"]);
    assert_eq!(found(&items, "cs")[0], "Change Session");
}

#[test]
fn equal_matches_keep_their_order() {
    let items = titles(&["Log 3", "Log 1", "Log 2"]);
    assert_eq!(found(&items, "log"), ["Log 3", "Log 1", "Log 2"]);
}

#[test]
fn the_title_counts_more_than_the_rest() {
    let items = [
        Item::new("a", "First").subtitle("zoom"),
        Item::new("b", "Second").keywords("zoom"),
        Item::new("c", "Zoom"),
    ];
    assert_eq!(found(&items, "zoom"), ["Zoom", "First", "Second"]);
    // A word may be in the title and the next one in the subtitle.
    assert_eq!(found(&items, "first zoom"), ["First"]);
    // Letters in order are not enough outside of the title.
    assert!(found(&items, "zm").iter().eq(["Zoom"]));
}

#[test]
fn accents_do_not_matter() {
    let items = titles(&["Résumé", "Cafe\u{301} noir", "Resume"]);
    for typed in ["resume", "RÉSUMÉ", "re\u{301}sume"] {
        assert_eq!(found(&items, typed).len(), 2, "{typed}");
    }
    assert_eq!(found(&items, "café"), ["Cafe\u{301} noir"]);
}

#[test]
fn found_letters_are_marked() {
    let mark = |title: &'static str, typed| marked(Item::new("", title), typed);
    assert_eq!(mark("Change Session", "ses ch"), "[Ch]ange [Ses]sion");
    assert_eq!(mark("Déjà vu", "ja"), "Dé[jà] vu");
    assert_eq!(mark("Cafe\u{301} noir", "fe n"), "Ca[fe\u{301}] [n]oir");
    assert_eq!(mark("日本 Tokyo", "kyo"), "日本 To[kyo]");
    assert_eq!(mark("日本 東京", "東京"), "日本 [東京]");
    let keyword = Item::new("", "Larger Text").keywords("zoom");
    assert_eq!(marked(keyword, "zoom"), "Larger Text");
}

#[test]
fn letters_of_the_subtitle_are_marked() {
    let item = Item::new("", "Site").subtitle("~/www/site-é/docs");
    let mut search = Search::new(&[Section::new(vec![item.clone()])]);
    search.find("docs");
    let marks = search.marks((0, 0), &item);
    let start = "~/www/site-é/".len();
    assert_eq!(marks.subtitle, vec![start..start + 4]);
    assert!(marks.title.is_empty());
}

#[test]
fn the_section_of_the_best_item_is_first() {
    let sections = [
        Section::titled("Panes", titles(&["Unsplit", "Close"])),
        Section::titled("Help", titles(&["About All Splits", "Split"])),
        Section::titled("More", titles(&["Split Again"])),
    ];
    let places = Search::new(&sections).find("split");
    assert_eq!(places, [(1, 1), (1, 0), (2, 0), (0, 0)]);
}

/// `cargo test --release -p dinorex-ui -- --ignored --nocapture ten_thousand`
#[test]
#[ignore = "a measure, for release builds"]
fn ten_thousand_items() {
    let verbs = ["Open", "Close", "Rename", "Move", "Split", "Résumé", "Find"];
    let nouns = ["session", "tab", "pane", "window", "project", "branch"];
    let items = (0..10_000).map(|index| {
        let (verb, noun) = (verbs[index % 7], nouns[index % 6]);
        Item::new(format!("{index}"), format!("{verb} {noun} number {index}"))
            .subtitle(format!("~/work/{noun}s/{verb}-{index}/src"))
            .keywords("sample words")
    });
    let sections = [Section::new(items.collect())];
    let start = std::time::Instant::now();
    let mut search = Search::new(&sections);
    println!("prepare: {:?}", start.elapsed());
    for typed in ["o", "ses", "tab mov", "resume 99", "src pane open", "zzzz"] {
        let mut times: Vec<_> = (0..50)
            .map(|_| {
                let start = std::time::Instant::now();
                let count = search.find(typed).len();
                (start.elapsed(), count)
            })
            .collect();
        times.sort();
        let ((median, count), (worst, _)) = (times[25], times[49]);
        println!("{typed:?}: {median:?}, worst {worst:?}, {count} found");
    }
}
