//! The first messages of the control connection.

use std::fmt;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Error, Result};

pub(crate) const CONTROL_PROTOCOL: &str = "rex.control.v1";

/// A token or a password: it must never reach a log.
#[derive(Clone, PartialEq, Deserialize)]
#[serde(transparent)]
pub struct Secret(pub(crate) String);

impl Secret {
    pub fn new(text: String) -> Self {
        Secret(text)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Hello {
    pub name: String,
    pub version: String,
    /// `None` for a server that does not know revisions.
    pub api_revision: Option<u32>,
    /// Continues the client of a lost connection.
    pub token: Option<Secret>,
}

impl Hello {
    pub fn to_text(&self) -> String {
        let mut hello = json!({
            "type": "hello",
            "client": {
                // Only an app is asked the questions of plugins and scripts.
                "kind": "app",
                "platform": "linux",
                "name": self.name,
                "version": self.version,
            },
        });
        if let Some(revision) = self.api_revision {
            hello["api_revision"] = revision.into();
        }
        if let Some(token) = &self.token {
            hello["reconnect_token"] = token.0.as_str().into();
        }
        hello.to_string()
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct Welcome {
    protocol: String,
    limits: Limits,
    pub client: Option<WelcomeClient>,
    /// Left out by servers from before revisions.
    #[serde(default)]
    pub api_revision: u32,
}

#[derive(Debug, Deserialize)]
struct Limits {
    max_message_bytes: usize,
}

#[derive(Debug, Deserialize)]
pub(crate) struct WelcomeClient {
    pub reconnect_token: Secret,
    /// The server kept the client: its sessions, blocks and sizes are still there.
    #[serde(default)]
    pub resumed: bool,
}

impl Welcome {
    pub fn parse(text: &str) -> Result<Welcome> {
        let bad = || Error::Incompatible("it did not send a welcome".into());
        let value: Value = serde_json::from_str(text).map_err(|_| bad())?;
        if value.get("type").and_then(Value::as_str) != Some("welcome") {
            return Err(bad());
        }
        let welcome = Welcome::deserialize(value).map_err(|_| bad())?;
        if welcome.protocol != CONTROL_PROTOCOL {
            return Err(Error::Incompatible(welcome.protocol));
        }
        Ok(welcome)
    }

    pub fn max_message(&self) -> usize {
        self.limits.max_message_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(api_revision: Option<u32>, token: Option<&str>) -> Value {
        let hello = Hello {
            name: "dinorex".into(),
            version: "0.1.0".into(),
            api_revision,
            token: token.map(|token| Secret(token.into())),
        };
        assert!(hello.to_text().len() < 512);
        serde_json::from_str(&hello.to_text()).unwrap()
    }

    #[test]
    fn a_new_client_sends_its_revision_and_no_token() {
        let hello = hello(Some(69), None);
        assert_eq!(hello["api_revision"], 69);
        assert_eq!(hello["client"]["kind"], "app");
        assert_eq!(hello.get("reconnect_token"), None);
    }

    #[test]
    fn an_old_server_gets_no_revision() {
        let hello = hello(None, Some("abc"));
        assert_eq!(hello.get("api_revision"), None);
        assert_eq!(hello["reconnect_token"], "abc");
    }

    #[test]
    fn reads_a_welcome_and_hides_its_token() {
        let text = r#"{"type":"welcome","protocol":"rex.control.v1","new":1,
            "limits":{"max_message_bytes":1048576},"api_revision":69,
            "client":{"id":"client:1","reconnect_token":"s3cret","resumed":true}}"#;
        let welcome = Welcome::parse(text).unwrap();
        assert_eq!(welcome.api_revision, 69);
        assert!(!format!("{welcome:?}").contains("s3cret"));
        assert!(welcome.client.unwrap().resumed);
    }

    #[test]
    fn a_welcome_without_a_revision_means_zero() {
        let text = r#"{"type":"welcome","protocol":"rex.control.v1","limits":{"max_message_bytes":65536}}"#;
        assert_eq!(Welcome::parse(text).unwrap().api_revision, 0);
    }

    #[test]
    fn refuses_another_protocol() {
        let text = r#"{"type":"welcome","protocol":"rex.control.v9","limits":{"max_message_bytes":65536}}"#;
        let error = Welcome::parse(text).unwrap_err();
        assert_eq!(error, Error::Incompatible("rex.control.v9".into()));
        assert!(Welcome::parse("{").is_err());
    }
}
