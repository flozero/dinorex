use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::spawn_blocking;

use super::drop::drop_items;
use super::pack::{PartWriter, Source};
use super::{BROWSER_FLAVOR, FS_FLAVOR, QUEUE, literal, new_ref};
use crate::data::Data;
use crate::helper::Helper;
use crate::ids::*;
use crate::rex::Rex;
use crate::transfer::{Meter, Transfer};
use crate::{Error, Result};

/// The files that were sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Uploaded {
    /// What was left out of the folders: sockets, devices and pipes.
    pub skipped: Vec<PathBuf>,
}

impl Rex {
    /// Copies files and folders of this computer into a folder of the server, one after the
    /// other. The server gives another name to one that is taken there, such as `a 2.txt`. After
    /// an error, the ones that were already complete stay.
    pub fn upload(&self, session: &SessionId, paths: &[&Path], folder: &str) -> Transfer<Uploaded> {
        let paths: Vec<PathBuf> = paths.iter().map(|path| path.to_path_buf()).collect();
        let (session, folder) = (session.clone(), folder.to_owned());
        self.transfer(async move |shared, meter| {
            let sources = sources(paths, &meter).await?;
            // A file browser is the only block that never replaces a file.
            let options = json!({"working_dir": folder});
            let browser = Helper::new(&shared, &session, BROWSER_FLAVOR, options).await?;
            let mut uploaded = Uploaded::default();
            for source in sources {
                let items = vec![source];
                let skipped = drop_items(&shared, &session, &browser.block, None, items, &meter);
                uploaded.skipped.extend(skipped.await?);
            }
            Ok(uploaded)
        })
    }

    /// Writes a new file on the server. Fails when the name is taken. The server cannot check it
    /// in the same step: a file that another program makes there meanwhile is replaced.
    pub fn write_file(&self, session: &SessionId, path: &str, content: Bytes) -> Transfer<()> {
        let (session, path) = (session.clone(), path.to_owned());
        self.transfer(async move |shared, meter| {
            #[derive(Deserialize)]
            struct Ready {
                ticket: String,
            }
            let name = path.rsplit('/').next().unwrap_or_default().to_owned();
            if matches!(name.as_str(), "" | "." | ".." | "~") {
                return Err(Error::Unable("this is not the name of a file".into()));
            }
            let size = content.len();
            let source = Source::Memory { name, content };
            source.count(&meter)?;
            let files = Helper::new(&shared, &session, FS_FLAVOR, json!({})).await?;
            if exists(&files, &path).await? {
                return Err(Error::Unable(format!("{path} already exists")));
            }
            let args = json!({
                "ref": new_ref("upload")?, "path": path, "roots": 1, "entries": 1, "size": size,
            });
            let ready: Ready = files.call("upload_begin", args).await?;
            let data = Data::with_ticket(&shared, &ready.ticket).await?;
            send(data, source, &meter).await.map(|_| ())
        })
    }
}

/// Asks for the same file twice: the server refuses that, unless there is no such file. It has
/// no simpler question, and a download that is not read would keep its place for a minute.
async fn exists(files: &Helper, path: &str) -> Result<bool> {
    let path = literal(path);
    let args = json!({"ref": new_ref("download")?, "paths": [path, path], "recursive": true});
    match files
        .call::<serde_json::Value>("download_begin", args)
        .await
    {
        Err(error) if error.code() == Some("not_found") => Ok(false),
        Err(error) if error.code().is_none() => Err(error),
        _ => Ok(true),
    }
}

/// Finds and counts what is to be sent.
pub(super) async fn sources(paths: Vec<PathBuf>, meter: &Meter) -> Result<Vec<Source>> {
    let meter = meter.clone();
    let counting = spawn_blocking(move || -> Result<Vec<Source>> {
        let sources: Vec<Source> = paths
            .iter()
            .map(|path| Source::new(path))
            .collect::<Result<_>>()?;
        for source in &sources {
            source.count(&meter)?;
        }
        Ok(sources)
    });
    counting.await.map_err(|_| Error::Closed)?
}

/// Sends one file or folder. Returns what was left out. When it is dropped before the end, the
/// server removes what it got.
pub(super) async fn send(mut data: Data, source: Source, meter: &Meter) -> Result<Vec<PathBuf>> {
    let (sender, mut parts) = mpsc::channel::<Bytes>(QUEUE);
    let meter = Arc::new(meter.clone());
    let packing = spawn_blocking(move || source.pack(PartWriter::new(sender), &meter));
    while let Some(part) = parts.recv().await {
        data.send(part).await?;
    }
    let skipped = packing.await.map_err(|_| Error::Closed)??;
    data.finish().await?;
    Ok(skipped)
}
