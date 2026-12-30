//! The hosts that the server knows: `rex hosts` and `init.lua` add them. This client only reads
//! them.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::parse;
use crate::shared::{Link, Shared};
use crate::view::or_default;

/// The server can start a block there: see [`crate::BlockSpec::on_host`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct KnownHost {
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// Its addresses, the best one first.
    #[serde(default, deserialize_with = "or_default")]
    pub endpoints: Vec<String>,
    /// Which server it is, when the server has met it.
    pub host_id: Option<String>,
}

impl KnownHost {
    pub fn name(&self) -> &str {
        match self.label.as_str() {
            "" => self.endpoints.first().unwrap_or(&self.id),
            label => label,
        }
    }
}

#[derive(Deserialize)]
struct List {
    #[serde(default, deserialize_with = "or_default")]
    hosts: Vec<Value>,
}

/// Reads the list. The app sees it once it is there.
pub(crate) fn refresh(shared: &Arc<Shared>, link: Link) {
    let shared = shared.clone();
    let question = shared.model().ask_known_hosts();
    shared.runtime.clone().spawn(async move {
        const METHOD: &str = "hosts.list";
        let answer = link.control.call(METHOD, &json!({})).await;
        match answer.and_then(|answer| parse::<List>(METHOD, answer.payload)) {
            Ok(list) => {
                let hosts = list.hosts.into_iter();
                let hosts = hosts.filter_map(|host| serde_json::from_value(host).ok());
                let hosts = hosts.collect();
                if shared.model().set_known_hosts(question, hosts) {
                    shared.changed();
                }
            }
            Err(error) if error.is_connection() => {}
            Err(error) => log::debug!("could not read the hosts of the server: {error}"),
        }
    });
}
