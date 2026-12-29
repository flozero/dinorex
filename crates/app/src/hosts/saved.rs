//! The remote hosts of the user, in `~/.config/dinorex/hosts.json`. No password is in it: an
//! address cannot have one.

use dinorex_ui::settings::{HighlightColor, HostIcon, Stored, files};
use rex_client::Address;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// As long as a name can be for the server.
pub const LONGEST_NAME: usize = 64;

/// How the user tells a host from the others: see [`SavedHost`].
#[derive(Clone, Copy, Default)]
pub struct Look<'a> {
    pub color: &'a str,
    pub icon: &'a str,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedHost {
    pub id: String,
    /// Empty: the name comes from the address.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub address: String,
    /// Which server it is, as the server said the first time. Empty: not known yet.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub host_id: String,
    /// Whether the user agrees that it is the server that others name with this `host_id`: see
    /// [`rex_client::Rex::vouch`]. `None`: not asked yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vouched: Option<bool>,
    /// The name of a [`HighlightColor`], for its icon. Empty: the one of the text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// The name of a [`HostIcon`]. Empty: the usual one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// The user has disconnected it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disconnected: bool,
}

impl SavedHost {
    pub fn color(&self) -> Option<HighlightColor> {
        HighlightColor::read(&self.color.as_str().into())
    }

    pub fn icon(&self) -> HostIcon {
        HostIcon::read(&self.icon.as_str().into()).unwrap_or_default()
    }

    pub fn name(&self) -> String {
        if !self.label.is_empty() {
            return self.label.clone();
        }
        match Address::read(&self.address) {
            Ok(address) => address.name(),
            Err(_) => self.address.clone(),
        }
    }
}

/// Where the list is, and what it had the last time.
#[derive(Default)]
pub struct File {
    /// `None` in tests that need none.
    path: Option<PathBuf>,
    /// The text that cannot be read. It is not written over.
    pub problem: Option<String>,
    /// The `host_id` of the server of this computer: no other host can be it.
    pub this_computer: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Written {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    this_computer: String,
    hosts: Vec<SavedHost>,
}

impl File {
    pub fn of_the_user() -> Self {
        Self::at(files::config_folder().map(|folder| folder.join("hosts.json")))
    }

    pub fn at(path: Option<PathBuf>) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }

    pub fn read(&mut self) -> Vec<SavedHost> {
        let Some(path) = &self.path else {
            return Vec::new();
        };
        let text = files::read(path).map_err(|error| error.to_string());
        let hosts = text.and_then(|text| parse(text.as_deref().unwrap_or_default()));
        self.problem = hosts.as_ref().err().cloned();
        let written = hosts.unwrap_or_default();
        self.this_computer = written.this_computer;
        written.hosts
    }

    /// Fails when the file cannot be written, or when it has a mistake of the user to correct.
    pub fn write(&self, hosts: Vec<SavedHost>) -> Result<(), String> {
        if let Some(problem) = &self.problem {
            return Err(format!("hosts.json has a mistake: {problem}"));
        }
        let Some(path) = &self.path else {
            return Ok(());
        };
        let text = serde_json::to_string_pretty(&Written {
            this_computer: self.this_computer.clone(),
            hosts,
        });
        let mut text = text.map_err(|error| error.to_string())?;
        text.push('\n');
        files::write_safely(path, &text).map_err(|error| error.to_string())
    }
}

fn parse(text: &str) -> Result<Written, String> {
    if text.trim().is_empty() {
        return Ok(Written::default());
    }
    let mut written: Written = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let mut hosts: Vec<SavedHost> = Vec::new();
    for host in std::mem::take(&mut written.hosts) {
        // Two hosts with one id would be mistaken for each other.
        if hosts.iter().all(|other| other.id != host.id) {
            hosts.push(host);
        }
    }
    Ok(Written { hosts, ..written })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(id: &str, label: &str, address: &str) -> SavedHost {
        SavedHost {
            id: id.into(),
            label: label.into(),
            address: address.into(),
            host_id: String::new(),
            vouched: None,
            color: String::new(),
            icon: String::new(),
            disconnected: false,
        }
    }

    #[test]
    fn a_host_without_label_has_the_name_of_its_computer() {
        assert_eq!(host("1", "", "ssh://me@studio:22").name(), "studio");
        assert_eq!(host("1", "Work", "ssh://studio").name(), "Work");
        assert_eq!(host("1", "", "not an address").name(), "not an address");
    }

    #[test]
    fn the_file_keeps_the_order_and_is_not_written_over_when_wrong() {
        let folder = std::env::temp_dir().join(format!("dinorex-hosts-{}", std::process::id()));
        let path = folder.join("hosts.json");
        let mut file = File::at(Some(path.clone()));
        assert_eq!(file.read(), []);
        file.this_computer = "mine".into();
        let hosts = vec![host("b", "", "ssh://b"), host("a", "A", "https://a")];
        file.write(hosts.clone()).unwrap();
        file.this_computer.clear();
        assert_eq!(file.read(), hosts);
        assert_eq!(file.this_computer, "mine");

        std::fs::write(&path, "{ oops").unwrap();
        assert_eq!(file.read(), []);
        assert!(file.write(hosts).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ oops");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn two_hosts_never_have_the_same_id() {
        let text = r#"{"hosts":[{"id":"a","address":"one"},{"id":"a","address":"two"}]}"#;
        let hosts = parse(text).unwrap().hosts;
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].address, "one");
    }
}
