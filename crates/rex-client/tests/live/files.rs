use std::ffi::OsStr;
use std::fs::File;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::time::{Duration, Instant};

use bytes::Bytes;
use rex_client::*;

use crate::client::{Client, read_until};
use crate::folder::{Folder, names, soon};
use crate::server::{Proxy, Server};

const GIB: u64 = 1024 * 1024 * 1024;

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// A session with nothing special in it: copies need one.
fn session(client: &Client) -> SessionId {
    client.session("files", &BlockSpec::command(&["cat"])).0
}

/// Waits until this much was copied.
fn wait_for(copy: &TransferControl, bytes: u64) {
    soon("some bytes", || copy.progress().bytes >= bytes);
}

/// A file with something at its start and its end, and nothing on the disk between them.
fn large(folder: &Path, name: &str, size: u64) -> std::path::PathBuf {
    let path = folder.join(name);
    let file = File::create(&path).unwrap();
    file.set_len(size).unwrap();
    file.write_all_at(b"start", 0).unwrap();
    file.write_all_at(b"the end", size - 7).unwrap();
    path
}

fn is_large(path: &Path, size: u64) -> bool {
    let file = File::open(path).unwrap();
    let mut end = [0; 7];
    file.read_exact_at(&mut end, size - 7).unwrap();
    file.metadata().unwrap().len() == size && end == *b"the end"
}

#[test]
#[ignore = "needs the rex command"]
fn a_folder_goes_there_and_comes_back() {
    let server = Server::start();
    let client = Client::far(&server.socket());
    let session = session(&client);
    let disk = Folder::new();
    let (there, back) = (disk.folder("there"), disk.folder("back"));

    let mine = disk.folder("mine");
    let odd = "é \n*[?'\"$(x)\\ .txt";
    std::fs::write(mine.join(odd), "odd").unwrap();
    std::fs::write(mine.join(OsStr::from_bytes(b"\xff\xfe")), "raw").unwrap();
    std::fs::write(mine.join("empty"), "").unwrap();
    let long = mine.join("d".repeat(90)).join("e".repeat(90));
    std::fs::create_dir_all(&long).unwrap();
    std::fs::write(long.join("f".repeat(200)), "long").unwrap();
    let script = mine.join("run.sh");
    std::fs::write(&script, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&script, PermissionsExt::from_mode(0o750)).unwrap();
    let secret = mine.join("secret");
    std::fs::create_dir(&secret).unwrap();
    std::fs::set_permissions(&secret, PermissionsExt::from_mode(0o700)).unwrap();
    symlink("run.sh", mine.join("link")).unwrap();
    symlink("/etc/passwd", mine.join("far-link")).unwrap();
    let _listener = UnixListener::bind(mine.join("socket")).unwrap();

    let copy = client.rex.upload(&session, &[&mine], text(&there));
    let control = copy.control();
    let skipped = copy.wait().unwrap().skipped;
    assert_eq!(skipped, [mine.join("socket")]);
    let progress = control.progress();
    assert_eq!(progress.files, 11);
    assert_eq!(
        (progress.bytes, progress.files),
        (progress.total_bytes, progress.total_files)
    );

    let copy = client
        .rex
        .download(&session, &[text(&there.join("mine"))], &back);
    let came = copy.wait().unwrap();
    assert_eq!(came.paths, [back.join("mine")]);
    assert_eq!(came.skipped, [Path::new("mine/far-link")]);
    let mut expected = names(&mine);
    expected.retain(|name| !["far-link", "socket"].contains(&name.as_str()));
    assert_eq!(names(&came.paths[0]), expected);
    let came = &came.paths[0];
    assert_eq!(std::fs::read_to_string(came.join(odd)).unwrap(), "odd");
    let inside = long.strip_prefix(&mine).unwrap().join("f".repeat(200));
    assert_eq!(std::fs::read_to_string(came.join(inside)).unwrap(), "long");
    let run = std::fs::metadata(came.join("link")).unwrap();
    assert_eq!(run.permissions().mode() & 0o777, 0o750);
    let secret = std::fs::metadata(came.join("secret")).unwrap();
    assert_eq!(secret.permissions().mode() & 0o777, 0o700);
    let before = std::fs::metadata(&script).unwrap().modified().unwrap();
    let gap = before.duration_since(run.modified().unwrap()).unwrap();
    assert!(gap < Duration::from_secs(1));

    // The block that did it is gone.
    let list = || {
        let request = serde_json::json!({ "session_id": session });
        let list = client
            .rex
            .call("session.list_blocks", request)
            .wait()
            .unwrap();
        list["blocks"].as_array().unwrap().len()
    };
    soon("the end of our blocks", || list() == 1);
}

#[test]
#[ignore = "needs the rex command"]
fn a_name_is_never_a_pattern() {
    let server = Server::start();
    let client = Client::far(&server.socket());
    let session = session(&client);
    let disk = Folder::new();
    let (there, back) = (disk.folder("th]e\\re"), disk.folder("back"));
    let odd = ["a]b", "a\\b", "{a,b}", "a[b]{c}\\]", "*", "q?", "~"];
    for name in odd {
        std::fs::write(there.join(name), name).unwrap();
        let path = there.join(name);
        let copy = client.rex.download(&session, &[text(&path)], &back);
        assert_eq!(copy.wait().unwrap().paths, [back.join(name)]);
        assert_eq!(std::fs::read_to_string(back.join(name)).unwrap(), name);
        let read = client.rex.read_file(&session, text(&path), 100);
        assert_eq!(read.wait().unwrap(), name);
        let written = client.rex.write_file(&session, text(&path), Bytes::new());
        assert!(written.wait().is_err(), "{name} was replaced");
    }
    for path in ["~", "/", text(&there.join(".."))] {
        let copy = client.rex.download(&session, &[path], &back);
        assert!(matches!(copy.wait(), Err(Error::Unable(_))), "{path}");
    }
}

#[test]
#[ignore = "needs the rex command"]
fn leaving_in_the_middle_of_a_copy_leaves_nothing() {
    let server = Server::start();
    let client = Client::far(&server.socket());
    let session = session(&client);
    let disk = Folder::new();
    let (mine, back) = (disk.folder("mine"), disk.folder("back"));
    large(&mine, "large", GIB);
    for number in 0..2000 {
        std::fs::write(mine.join(number.to_string()), "x").unwrap();
    }
    let copy = client.rex.download(&session, &[text(&mine)], &back);
    wait_for(&copy.control(), 50_000_000);
    assert_eq!(names(&back).len(), 1);
    let start = Instant::now();
    client.rex.close();
    // A disk that takes longer is given up: the next copy removes the rest.
    if start.elapsed() < Duration::from_secs(10) {
        // At once: the app ends now.
        assert_eq!(names(&back), Vec::<String>::new());
    }
    assert_eq!(copy.wait(), Err(Error::Closed));
}

#[test]
#[ignore = "needs the rex command"]
fn nothing_is_ever_replaced() {
    let server = Server::start();
    let client = Client::far(&server.socket());
    let session = session(&client);
    let disk = Folder::new();
    let (there, back) = (disk.folder("there"), disk.folder("back"));
    let file = disk.file("a.txt", b"new");
    std::fs::write(there.join("a.txt"), "old").unwrap();
    std::fs::write(back.join("a.txt"), "old").unwrap();

    let copy = client.rex.upload(&session, &[&file, &file], text(&there));
    copy.wait().unwrap();
    assert_eq!(names(&there), ["a 2.txt", "a 3.txt", "a.txt"]);
    assert_eq!(std::fs::read(there.join("a.txt")).unwrap(), b"old");
    assert_eq!(std::fs::read(there.join("a 3.txt")).unwrap(), b"new");

    let paths = [text(&there.join("a.txt")).to_owned()];
    for _ in 0..2 {
        let copy = client.rex.download(&session, &[&paths[0]], &back);
        copy.wait().unwrap();
    }
    assert_eq!(names(&back), ["a 2.txt", "a 3.txt", "a.txt"]);

    let new = there.join("new [1].txt");
    let write = |text_: &'static str| {
        let content = Bytes::from(text_);
        client.rex.write_file(&session, text(&new), content).wait()
    };
    write("one").unwrap();
    let error = write("two").unwrap_err();
    assert!(error.to_string().ends_with("already exists"), "{error}");
    let read = |limit| client.rex.read_file(&session, text(&new), limit).wait();
    assert_eq!(read(3).unwrap(), "one");
    assert!(matches!(read(2), Err(Error::Unable(_))));
    let missing = client
        .rex
        .download(&session, &["/no/such/file"], &back)
        .wait();
    assert_eq!(missing.unwrap_err().code(), Some("not_found"));
}

#[test]
#[ignore = "needs the rex command"]
fn a_folder_is_listed() {
    let server = Server::start();
    let client = Client::connect(&server.socket());
    let disk = Folder::new();
    let folder = disk.folder("listed");
    std::fs::create_dir(folder.join("sub")).unwrap();
    std::fs::write(folder.join(".hidden"), "").unwrap();
    symlink("sub", folder.join("to-sub")).unwrap();
    let (session, block) = client.session("list", &BlockSpec::command(&["cat"]));
    let list = |path: &Path, prefix: &str| {
        let list = client.rex.list_folder(&session, &block, text(path), prefix);
        let mut list = list.wait().unwrap();
        list.entries.sort_by(|a, b| a.name.cmp(&b.name));
        list
    };
    let entry = |name: &str, symlink: bool, file: bool| Entry {
        name: name.into(),
        symlink,
        file,
    };
    let all = list(&folder, "");
    assert_eq!(all.status, FolderStatus::Ok);
    let expected = [
        entry(".hidden", false, true),
        entry("sub", false, false),
        entry("to-sub", true, false),
    ];
    assert_eq!(all.entries, expected);
    assert_eq!(list(&folder, "to").entries.len(), 1);
    assert_eq!(list(&folder.join("none"), "").status, FolderStatus::Missing);
    assert_eq!(
        list(&folder.join(".hidden"), "").status,
        FolderStatus::NotDir
    );
}

/// Stops a large copy in the middle, then makes it again.
fn stopped(stop: impl Fn(&Proxy, &TransferControl), expected: Error) {
    let server = Server::start();
    let proxy = Proxy::start(&server);
    let client = Client::far(&proxy.socket);
    let session = session(&client);
    let disk = Folder::new();
    let (there, back) = (disk.folder("there"), disk.folder("back"));
    let file = large(&disk.folder("mine"), "large", GIB);

    let up = || client.rex.upload(&session, &[&file], text(&there));
    let copy = up();
    wait_for(&copy.control(), 50_000_000);
    stop(&proxy, &copy.control());
    assert_eq!(copy.wait().unwrap_err(), expected);
    soon("a clean folder there", || names(&there).is_empty());

    let source = text(&file).to_owned();
    let down = || client.rex.download(&session, &[&source], &back);
    client.wait("the connection", State::is_connected);
    let copy = down();
    wait_for(&copy.control(), 50_000_000);
    assert_eq!(names(&back).len(), 1);
    assert!(names(&back)[0].starts_with(".dinorex-"));
    stop(&proxy, &copy.control());
    assert_eq!(copy.wait().unwrap_err(), expected);
    soon("a clean folder here", || names(&back).is_empty());

    client.wait("the connection", State::is_connected);
    up().wait().unwrap();
    down().wait().unwrap();
    assert!(is_large(&there.join("large"), GIB));
    assert!(is_large(&back.join("large"), GIB));
}

#[test]
#[ignore = "needs the rex command"]
fn a_cancelled_copy_leaves_nothing() {
    stopped(|_, copy| copy.cancel(), Error::Cancelled);
}

#[test]
#[ignore = "needs the rex command"]
fn a_copy_that_lost_its_connection_leaves_nothing() {
    stopped(|proxy, _| proxy.cut(), Error::ConnectionLost);
}

#[test]
#[ignore = "needs the rex command"]
fn many_files_and_many_copies_at_once() {
    const FILES: usize = 10_000;
    let server = Server::start();
    let client = Client::far(&server.socket());
    let session = session(&client);
    let disk = Folder::new();
    let (there, back) = (disk.folder("there"), disk.folder("back"));
    let mine = disk.folder("many");
    for number in 0..FILES {
        std::fs::write(mine.join(format!("{number}.txt")), number.to_string()).unwrap();
    }
    let start = Instant::now();
    client
        .rex
        .upload(&session, &[&mine], text(&there))
        .wait()
        .unwrap();
    let up = start.elapsed();
    std::fs::remove_dir_all(&mine).unwrap();
    let there = there.join("many");
    let came = client
        .rex
        .download(&session, &[text(&there)], &back)
        .wait()
        .unwrap();
    println!("{FILES} files: up {up:?}, down {:?}", start.elapsed() - up);
    assert_eq!(names(&came.paths[0]).len(), FILES);
    assert_eq!(
        std::fs::read(came.paths[0].join("9999.txt")).unwrap(),
        b"9999"
    );

    let path = |number: usize| text(&there.join(format!("{number}.txt"))).to_owned();
    let copies: Vec<_> = (0..40)
        .map(|number| client.rex.download(&session, &[&path(number)], &back))
        .collect();
    for copy in copies {
        copy.wait().unwrap();
    }
    assert_eq!(names(&back).len(), 41);
}

#[test]
#[ignore = "needs the rex command"]
fn dropped_files_are_typed_as_paths() {
    let server = Server::start();
    let disk = Folder::new();
    let file = disk.file("it's.txt", b"hi");
    let folder = disk.folder("a folder");
    std::fs::write(folder.join("in"), "x").unwrap();
    let picture = Dropped::File {
        name: "picture.png".into(),
        content: Bytes::from_static(b"png"),
    };
    let all = vec![Dropped::Path(file), Dropped::Path(folder), picture];
    let give = |client: &Client, (session, block): &(SessionId, BlockId), content, last: &str| {
        let given = client.rex.drop_on(session, block, None, content);
        given.wait().unwrap();
        let text = || client.rex.text(session, block).wait().unwrap();
        // Long paths go over several lines.
        let typed = || text().replace('\n', "");
        let name = last.split('.').next().unwrap();
        soon(last, || typed().contains(name));
        typed()
    };
    let program = BlockSpec::command(&["cat"]);

    // A server that sees our files gets their paths. What is only in memory is still copied.
    let client = Client::connect(&server.socket());
    let near = client.session("near", &program);
    assert!(client.rex.shares_files_with(&near.0, &near.1));
    let typed = give(&client, &near, all.clone(), "picture.png");
    let own = text(&disk.folder("")).to_owned();
    assert!(typed.starts_with(&own), "{typed}");
    client.rex.close();

    // Another one gets copies: beside a program, in a folder of the server.
    let client = Client::far(&server.socket());
    let far = client.session("far", &program);
    // At first the server takes the new program for a shell that waits.
    std::thread::sleep(Duration::from_secs(1));
    let typed = give(&client, &far, all.clone(), "picture.png");
    assert!(
        typed.contains("uploads") && !typed.contains(&own),
        "{typed}"
    );
    let large = large(&disk.folder("big"), "large", 200 * 1024 * 1024);
    let content = vec![Dropped::Path(large)];
    let refused = client.rex.drop_on(&far.0, &far.1, None, content);
    let error = refused.wait().unwrap_err();
    assert_eq!(error.code(), Some("too_large"));

    // At the prompt of a shell, in its folder.
    let folder = disk.folder("shell");
    let shell = client.session("prompt", &BlockSpec::shell().in_folder(text(&folder)));
    let mut terminal = client.rex.open_terminal(&shell.0, &shell.1).unwrap();
    read_until(&mut terminal, "$ ");
    give(&client, &shell, all, "picture.png");
    assert_eq!(names(&folder), ["a folder", "it's.txt", "picture.png"]);
    assert_eq!(names(&folder.join("a folder")), ["in"]);
    let content = vec![Dropped::Text("some text".into())];
    give(&client, &shell, content, "some text");
}

#[test]
#[ignore = "needs the rex command"]
fn a_file_is_dragged_out_of_the_file_browser() {
    let server = Server::start();
    let client = Client::far(&server.socket());
    let disk = Folder::new();
    let (there, back) = (disk.folder("there"), disk.folder("back"));
    std::fs::create_dir(there.join("one")).unwrap();
    std::fs::write(there.join("one/file"), "x").unwrap();
    let mut browser = BlockSpec::new("com.superlogical.fs.browser");
    browser
        .options
        .insert("working_dir".into(), text(&there).into());
    let (session, block) = client.session("browser", &browser);
    let mut terminal = client.rex.open_terminal(&session, &block).unwrap();
    read_until(&mut terminal, "one");
    let find = |y| {
        let at = Cell { x: 4, y };
        client.rex.drag(&session, &block, at).wait().unwrap().pop()
    };
    let item = (0..6).find_map(find).expect("nothing to drag");
    assert_eq!(item.name.as_deref(), Some("one"));
    let copy = client.rex.download_dragged(&session, &block, &item, &back);
    assert_eq!(copy.wait().unwrap().paths, [back.join("one")]);
    assert_eq!(names(&back.join("one")), ["file"]);

    // A file that grew since the drag comes whole.
    std::fs::remove_dir_all(there.join("one")).unwrap();
    std::fs::write(there.join("one"), "x").unwrap();
    client
        .rex
        .run_action(
            "com.superlogical.fs.reload",
            &Default::default(),
            Origin::Palette,
            Some((&session, &block)),
        )
        .wait()
        .unwrap();
    let file = || (0..6).find_map(find).filter(|item| item.kind == "file");
    soon("the file", || file().is_some());
    let item = file().unwrap();
    std::fs::write(there.join("one"), "longer now").unwrap();
    let copy = client.rex.download_dragged(&session, &block, &item, &back);
    let path = &copy.wait().unwrap().paths[0];
    assert_eq!(std::fs::read_to_string(path).unwrap(), "longer now");
}

/// `cargo test -p rex-client --release --test live files::speed -- --ignored --nocapture`
#[test]
#[ignore = "needs the rex command"]
fn speed() {
    const SIZE: u64 = 1024 * 1024 * 1024;
    let server = Server::start();
    let client = Client::far(&server.socket());
    let session = session(&client);
    let disk = Folder::new();
    let (there, back) = (disk.folder("there"), disk.folder("back"));
    let file = large(&disk.folder("here"), "large", SIZE);
    let show = |what: &str, start: std::time::Instant| {
        let speed = SIZE as f64 / start.elapsed().as_secs_f64() / 1e6;
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let memory = status.lines().find(|line| line.starts_with("VmHWM"));
        println!("{what}: {speed:.0} MB/s, most memory: {}", memory.unwrap());
    };
    let start = std::time::Instant::now();
    let copy = client.rex.upload(&session, &[&file], text(&there));
    copy.wait().unwrap();
    show("upload", start);
    let start = std::time::Instant::now();
    let copy = client
        .rex
        .download(&session, &[text(&there.join("large"))], &back);
    copy.wait().unwrap();
    show("download", start);
    assert!(is_large(&back.join("large"), SIZE));
}
