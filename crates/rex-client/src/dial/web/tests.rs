use super::*;
use crate::address::Address;

fn finder(address: &str) -> Finder {
    match Address::read(address) {
        Ok(Address::Web(address)) => Finder::new(address),
        other => panic!("{other:?}"),
    }
}

fn attempts(finder: &Finder) -> Vec<Vec<(bool, u16)>> {
    let mut groups = Vec::new();
    for sites in finder.attempts() {
        groups.push(sites.iter().map(|site| (site.secure, site.port)).collect());
    }
    groups
}

#[test]
fn a_bare_name_tries_https_first_on_both_ports() {
    let finder = finder("studio.example");
    assert_eq!(
        attempts(&finder),
        [vec![(true, 443), (true, 7297)], vec![(false, 7297)]]
    );
    // Once it had HTTPS, HTTP is not tried any more.
    finder.was_secure.store(true, Ordering::Relaxed);
    assert_eq!(attempts(&finder), [vec![(true, 443), (true, 7297)]]);
}

#[test]
fn https_never_becomes_http() {
    assert_eq!(
        attempts(&finder("https://box")),
        [vec![(true, 443), (true, 7297)]]
    );
    assert_eq!(attempts(&finder("https://box:9000")), [vec![(true, 9000)]]);
    assert_eq!(
        attempts(&finder("box/rex")),
        [vec![(true, 443), (true, 7297)]]
    );
    assert_eq!(
        attempts(&finder("box:9000")),
        [vec![(true, 9000)], vec![(false, 9000)]]
    );
    assert_eq!(attempts(&finder("http://box:9000")), [vec![(false, 9000)]]);
}

#[test]
fn a_bad_certificate_stops_the_search() {
    assert!(!can_be_http(&Error::Certificate("it has expired".into())));
    assert!(!can_be_http(&Error::HttpStatus(403)));
    assert!(can_be_http(&Error::NotSecure));
    assert!(can_be_http(&Error::ServerNotRunning));
}
