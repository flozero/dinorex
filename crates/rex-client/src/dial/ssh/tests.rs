use super::*;
use crate::address::Address;
use crate::testing::{Place, parts};

fn arguments(address: &str) -> Vec<String> {
    let Ok(Address::Ssh(address)) = Address::read(address) else {
        panic!("{address}");
    };
    let command = Ssh::new(address, Programs::default()).command(Path::new("/run/ctl"));
    let arguments = command.as_std().get_args();
    arguments
        .map(|one| one.to_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_host_comes_after_the_options() {
    let arguments = arguments("ssh://alice@studio:2222/run/rex.sock");
    let end = &arguments[arguments.len() - 7..];
    assert_eq!(end, ["-p", "2222", "-l", "alice", "--", "studio", "sh"]);
}

#[test]
fn a_refusal_waits_for_the_user() {
    assert!(is_refusal("alice@box: Permission denied (publickey)."));
    assert!(!is_refusal(
        "ssh: connect to host box port 22: Connection refused"
    ));
}

#[test]
fn what_is_shown_has_no_escapes() {
    assert_eq!(clean("\x1b[31mred\x07\r\nnext\n"), "[31mred\nnext");
}

/// An `ssh` that has printed this, and then does nothing.
fn stuck(said: &str) -> Running {
    let mut process = Command::new("sleep")
        .arg("1000")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    Running {
        input: process.stdin.take().unwrap(),
        lines: Lines::new(process.stdout.take().unwrap()),
        process,
        folder: PrivateFolder::new().unwrap(),
        said: Arc::new(SyncMutex::new(said.to_owned())),
        carried: None,
        sockets: 0,
    }
}

/// How long a connection waits for this `ssh`, and why it ends.
async fn wait_of(said: &str) -> (u64, Error) {
    let mut running = stuck(said);
    let mut asking = Questions::listen(&running.folder.path().join("ask")).unwrap();
    let (place, _listener) = Place::new("ssh");
    let shared = parts(&place).shared;
    let start = Instant::now();
    let longest = Duration::from_secs(3600);
    let end = timeout(longest, running.enter(&mut asking, &shared)).await;
    let Ok(Err(error)) = end else {
        panic!("{end:?}");
    };
    (start.elapsed().as_secs(), error)
}

#[tokio::test(start_paused = true)]
async fn an_ssh_that_only_talks_has_an_end() {
    let (wait, error) = wait_of("").await;
    assert_eq!(wait, SILENCE.as_secs());
    assert!(!error.needs_user(), "{error:?}");
    let (wait, error) = wait_of("Welcome").await;
    assert_eq!(wait, PATIENCE.as_secs());
    assert!(!error.needs_user(), "{error:?}");
    let link = "To sign in, visit https://login.example/a";
    let (wait, error) = wait_of(link).await;
    assert_eq!(wait, PATIENCE.as_secs());
    // Each attempt would show another link.
    assert_eq!(error, Error::NotSignedIn { said: link.into() });
    assert!(error.needs_user());
}
