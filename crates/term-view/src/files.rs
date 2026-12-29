//! Whose files a terminal shows: the ones of this computer, or of the machine of its server.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use dinorex_term::Files;
use rex_client::{BlockId, FolderStatus, Rex, SessionId};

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
    /// It can wait for the server: do not call it on the thread that draws.
    pub fn look<T>(&self, look: impl FnOnce(&Files) -> T) -> T {
        let Some(server) = &self.server else {
            return look(&Files::here(&self.folder));
        };
        look(&Files {
            folder: &self.folder,
            home: server.home(),
            host: server.host.clone(),
            exists: &|path| server.has(path),
        })
    }
}

/// The folders of another machine, as its server lists them.
pub(crate) struct ServerFiles {
    rex: Rex,
    session: SessionId,
    block: BlockId,
    host: String,
    asked: Instant,
    home: Mutex<Option<PathBuf>>,
    folders: Mutex<HashMap<PathBuf, HashSet<String>>>,
}

/// The machine of an address such as `file://name/path`.
fn host_of(address: &str) -> Option<&str> {
    let (host, _) = address.strip_prefix("file://")?.split_once('/')?;
    Some(host)
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ServerFiles {
    fn home(&self) -> Option<PathBuf> {
        let mut home = lock(&self.home);
        if home.is_none() {
            let folder = self.rex.list_folder(&self.session, &self.block, "~/", "");
            *home = folder.wait().ok().map(|folder| folder.path.into());
        }
        home.clone()
    }

    fn has(&self, path: &Path) -> bool {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            // `..` and `/` are folders themselves.
            return self.lists(path, |_| true);
        };
        let name = name.to_string_lossy();
        self.lists(folder, |names| names.contains(&*name))
    }

    fn lists(&self, folder: &Path, check: impl FnOnce(&HashSet<String>) -> bool) -> bool {
        let mut folders = lock(&self.folders);
        let names = folders.entry(folder.to_owned()).or_insert_with(|| {
            let path = folder.to_string_lossy();
            let answer = self
                .rex
                .list_folder(&self.session, &self.block, &path, "")
                .wait();
            match answer {
                Ok(folder) if folder.status == FolderStatus::Ok => {
                    let names = folder.entries.into_iter().map(|entry| entry.name);
                    // So that an empty folder is not a missing one.
                    names.chain([".".to_owned()]).collect()
                }
                _ => HashSet::new(),
            }
        });
        !names.is_empty() && check(names)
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
                rex: self.rex.clone(),
                session: self.session.clone(),
                block: self.block.clone(),
                host,
                asked: Instant::now(),
                home: Mutex::default(),
                folders: Mutex::default(),
            })
        });
        self.server_files = Some(files.clone());
        files
    }
}
