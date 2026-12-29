//! Whose files a terminal shows: the ones of this computer, or of the machine of its server.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use dinorex_term::Files;
use futures::FutureExt;
use futures::future::{BoxFuture, Shared};
use rex_client::FolderStatus;

use crate::view::TerminalView;

/// Programs that show the files of a machine that nobody can ask.
const ELSEWHERE: [&str; 7] = [
    "ssh",
    "mosh-client",
    "telnet",
    "docker",
    "podman",
    "kubectl",
    "nc",
];
/// How long the answers of the server count.
const FRESH: Duration = Duration::from_secs(5);

/// Where to look for the files that a text names.
#[derive(Clone)]
pub(crate) struct Source {
    folder: Arc<Path>,
    server: Option<Arc<ServerFiles>>,
}

impl Source {
    /// Looks with what is known. As long as a folder is missing, it asks the server for it and
    /// looks again: no thread waits.
    pub async fn look<T>(&self, look: impl Fn(&Files) -> T) -> T {
        let Some(server) = &self.server else {
            return look(&Files::here(&self.folder));
        };
        let home = server.folder("~/").await.map(|home| home.path.clone());
        loop {
            match self.look_at_known(server, home.clone(), &look) {
                Ok(found) => return found,
                Err(missing) => missing.await,
            };
        }
    }

    /// The error is a folder to wait for.
    fn look_at_known<T>(
        &self,
        server: &ServerFiles,
        home: Option<PathBuf>,
        look: impl Fn(&Files) -> T,
    ) -> Result<T, Listing> {
        let missing = Cell::new(None);
        let exists = |path: &Path| {
            server.has(path).unwrap_or_else(|unknown| {
                missing.set(Some(unknown));
                false
            })
        };
        let found = look(&Files {
            folder: &self.folder,
            home,
            host: server.host.clone(),
            exists: &exists,
        });
        missing.take().map_or(Ok(found), Err)
    }
}

/// A folder of the server. `None` when it is not there, or when the server does not say.
type Listing = Shared<BoxFuture<'static, Option<Arc<Folder>>>>;

struct Folder {
    path: PathBuf,
    names: HashSet<String>,
}

/// The folders of another machine, as its server lists them.
pub(crate) struct ServerFiles {
    host: String,
    asked: Instant,
    list: Box<dyn Fn(&str) -> Listing + Send + Sync>,
    folders: Mutex<HashMap<String, Listing>>,
}

/// The machine of an address such as `file://name/path`.
fn host_of(address: &str) -> Option<&str> {
    let (host, _) = address.strip_prefix("file://")?.split_once('/')?;
    Some(host)
}

impl ServerFiles {
    /// Each folder is asked for once.
    fn folder(&self, path: &str) -> Listing {
        let mut folders = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        let known = folders.entry(path.to_owned());
        known.or_insert_with(|| (self.list)(path)).clone()
    }

    /// Whether it is there. When that is not known yet, the folder to wait for.
    fn has(&self, path: &Path) -> Result<bool, Listing> {
        let (parent, name) = match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) => (parent, Some(name.to_string_lossy())),
            // `..` and `/` are folders themselves.
            _ => (path, None),
        };
        let listing = self.folder(&parent.to_string_lossy());
        let Some(folder) = listing.peek() else {
            return Err(listing);
        };
        Ok(folder
            .as_ref()
            .is_some_and(|folder| name.is_none_or(|name| folder.names.contains(&*name))))
    }
}

impl TerminalView {
    /// Whether its files are the ones of another computer than this one.
    pub fn is_elsewhere(&self) -> bool {
        let is_known = self.rex.state().session_of(&self.block).is_some();
        is_known && !self.rex.shares_files_with(&self.session, &self.block)
    }

    /// `None` when nobody can say what is there.
    pub(crate) fn files(&mut self) -> Option<Source> {
        let state = self.rex.state();
        let status = state.blocks.get(&self.block);
        let process = status.and_then(|status| status.process.as_ref());
        if process.is_some_and(|process| ELSEWHERE.contains(&process.name.as_str())) {
            return None;
        }
        // Not every shell says its folder, but the server knows the one of the program.
        let of_process = || process.and_then(|process| process.cwd.as_deref());
        let folder = self.frame.folder.clone();
        let folder = folder.or_else(|| of_process().map(|folder| Path::new(folder).into()))?;
        let host = status.and_then(|status| host_of(status.pwd.as_deref()?));
        let host = host.unwrap_or_default().to_owned();
        let server = self.is_elsewhere().then(|| self.server_files(host));
        Some(Source { folder, server })
    }

    fn server_files(&mut self, host: String) -> Arc<ServerFiles> {
        let known = self.server_files.take();
        let files = known.filter(|files| files.asked.elapsed() < FRESH);
        let files = files.unwrap_or_else(|| {
            Arc::new(ServerFiles {
                host,
                asked: Instant::now(),
                list: self.list_folders(),
                folders: Mutex::default(),
            })
        });
        self.server_files = Some(files.clone());
        files
    }

    fn list_folders(&self) -> Box<dyn Fn(&str) -> Listing + Send + Sync> {
        let (rex, session, block) = (self.rex.clone(), self.session.clone(), self.block.clone());
        Box::new(move |path| {
            let answer = rex.list_folder(&session, &block, path, "");
            let listing = async move {
                let folder = answer.await.ok()?;
                let is_there = folder.status == FolderStatus::Ok;
                let names = folder.entries.into_iter().map(|entry| entry.name);
                is_there.then(|| {
                    Arc::new(Folder {
                        path: folder.path.into(),
                        names: names.collect(),
                    })
                })
            };
            listing.boxed().shared()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::channel::oneshot;

    fn folder(path: &str, names: &[&str]) -> Option<Arc<Folder>> {
        Some(Arc::new(Folder {
            path: path.into(),
            names: names.iter().map(|name| name.to_string()).collect(),
        }))
    }

    #[test]
    fn a_search_holds_no_thread_while_the_server_is_silent() {
        let (answer, waiting) = oneshot::channel();
        let waiting = Mutex::new(Some(waiting));
        let list = move |path: &str| match path {
            "~/" => async { folder("/home/ada", &[]) }.boxed().shared(),
            // It panics when it is asked for twice.
            "/srv" => {
                let waiting = waiting.lock().unwrap().take().unwrap();
                waiting.map(|names| names.unwrap()).boxed().shared()
            }
            _ => async { None }.boxed().shared(),
        };
        let source = Source {
            folder: Path::new("/srv").into(),
            server: Some(Arc::new(ServerFiles {
                host: String::new(),
                asked: Instant::now(),
                list: Box::new(list),
                folders: Mutex::default(),
            })),
        };
        let look = |path: &'static str| source.look(move |files| (files.exists)(Path::new(path)));
        assert_eq!(look("/srv/a.txt").now_or_never(), None);
        assert_eq!(look("/srv/a.txt").now_or_never(), None);
        assert!(answer.send(folder("/srv", &["a.txt"])).is_ok());
        assert_eq!(look("/srv/a.txt").now_or_never(), Some(true));
        assert_eq!(look("/srv/b.txt").now_or_never(), Some(false));
        assert_eq!(look("/gone/a.txt").now_or_never(), Some(false));
        let home = source.look(|files| files.home.clone());
        assert_eq!(home.now_or_never(), Some(Some("/home/ada".into())));
    }
}
