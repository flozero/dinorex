//! The ids of the server, one type each so they cannot be mixed up.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

const PENDING: &str = "pending:";

macro_rules! id {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub(crate) Arc<str>);

        impl $name {
            pub fn new(id: &str) -> Self {
                Self(id.into())
            }

            /// True while the server has not given its real id.
            pub fn is_pending(&self) -> bool {
                is_pending(&self.0)
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    )*};
}

id! {
    /// A session: a group of windows.
    SessionId,
    /// A window: a tab of a session.
    WindowId,
    /// A layer of a window: the tiled layout, or a floating one.
    LayerId,
    /// A split of a layout.
    SplitId,
    /// A block: one pane.
    BlockId,
    /// A client connected to the server.
    ClientId,
}

/// What the server made of something created here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made<Id> {
    /// It has not answered.
    Waiting,
    /// Its id. An id of the server stays itself.
    As(Id),
    Refused,
}

/// An id made here, for something the server has not created yet.
pub(crate) fn pending(kind: &str, number: u64) -> Arc<str> {
    format!("{PENDING}{kind}:{number}").into()
}

pub(crate) fn is_pending(id: &str) -> bool {
    id.starts_with(PENDING)
}
