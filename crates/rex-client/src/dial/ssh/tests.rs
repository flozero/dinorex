use super::*;
use crate::address::Address;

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
