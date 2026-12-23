//! One running `ledgerd app` per data directory.
//!
//! The running instance holds an exclusive lock on `ledgerd.lock` (`File::try_lock`; the OS
//! releases it when the process ends, even after a crash) and writes
//! `{"pid","port","instanceId","dataDir"}` there, with a copy in `ledgerd.instance.json`, because
//! on Windows the lock file cannot be read while locked. A second start finds the lock taken, reads
//! the record ([`read_info`]), asks `GET /health` and, if that very instance answers, opens the
//! browser on it and exits with code 0. `ledgerd mcp` finds the program the same way.
//!
//! **Only the instance named in the record is the directory's program** ([`is_ours`]): another
//! `ledgerd` on the usual port serves other books or another user of the computer. A directory
//! copied with its files brings the record of the original along, so the record names its
//! directory, and in any other directory it does not count as a record.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read as _, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::paths::{Layout, write_atomic};

/// What the running instance writes into the lock file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceInfo {
    pub pid: u32,
    pub port: u16,
    pub instance_id: String,
}

/// The record of the running instance as stored in its files.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(flatten)]
    info: InstanceInfo,
    /// The data directory the instance serves ([`place_of`]).
    data_dir: String,
}

/// The lock of the running instance; released when dropped (or when the process ends).
#[derive(Debug)]
pub struct InstanceLock {
    file: File,
    layout: Layout,
}

/// Result of [`acquire`].
#[derive(Debug)]
pub enum Acquire {
    Acquired(InstanceLock),
    /// Another process holds the lock.
    Busy,
}

/// Tries to take the lock of the data directory.
pub fn acquire(layout: &Layout) -> std::io::Result<Acquire> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(layout.lock_file())?;
    match file.try_lock() {
        Ok(()) => Ok(Acquire::Acquired(InstanceLock {
            file,
            layout: layout.clone(),
        })),
        Err(TryLockError::WouldBlock) => Ok(Acquire::Busy),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

impl InstanceLock {
    /// Writes the instance information (replacing the content of a previous run).
    pub fn write_info(&mut self, info: &InstanceInfo) -> std::io::Result<()> {
        let text = serde_json::to_vec(&Record {
            info: info.clone(),
            data_dir: place_of(&self.layout)?,
        })
        .map_err(std::io::Error::other)?;
        self.file.set_len(0)?;
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&text)?;
        self.file.sync_all()?;
        write_atomic(&self.layout.instance_file(), &text)
    }
}

/// The data directory as the record names it: absolute, without symbolic links.
fn place_of(layout: &Layout) -> std::io::Result<String> {
    Ok(std::fs::canonicalize(layout.root())?
        .to_string_lossy()
        .into_owned())
}

/// Information about the instance last started on the data directory; only `GET /health` tells
/// whether it is still running ([`is_ours`]). `None` if there was none, or if the record belongs to
/// another directory (this one is its copy).
pub fn read_info(layout: &Layout) -> Option<InstanceInfo> {
    let place = place_of(layout).ok()?;
    [layout.lock_file(), layout.instance_file()]
        .iter()
        .find_map(|file| {
            // saturate: a file that cannot be read or is not a record gives no information
            serde_json::from_slice::<Record>(&std::fs::read(file).ok()?).ok()
        })
        .filter(|record| record.data_dir == place)
        .map(|record| record.info)
}

/// `GET /health` of a local port with a short timeout; the JSON body when it answers.
pub fn probe_health(port: u16, timeout: Duration) -> Option<Value> {
    probe_health_at(SocketAddr::from(([127, 0, 0, 1], port)), timeout)
}

/// [`probe_health`] of any address: also `ledgerd health`, the healthcheck of the container
/// image without a shell (the container image of the hosted build).
pub fn probe_health_at(addr: SocketAddr, timeout: Duration) -> Option<Value> {
    let mut stream = TcpStream::connect_timeout(&addr, timeout).ok()?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    let request = format!("GET /health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).ok()?;
    let text = String::from_utf8_lossy(&response);
    let (head, body) = text.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") {
        return None;
    }
    // saturate: a health response with a body that is not JSON gives no information about the
    // instance
    serde_json::from_str(body.trim()).ok()
}

/// Whether a `/health` response comes from any `ledgerd`, including one for another data directory.
pub fn is_program(health: &Value) -> bool {
    health["app"] == "oblik"
}

/// Whether a `/health` response comes from exactly this instance.
pub fn is_ours(health: &Value, instance_id: &str) -> bool {
    is_program(health) && health["instanceId"].as_str() == Some(instance_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_lock_is_refused_until_the_first_is_released() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        let Acquire::Acquired(mut first) = acquire(&layout).unwrap() else {
            panic!("the first lock must be acquired")
        };
        let info = InstanceInfo {
            pid: 42,
            port: 17380,
            instance_id: "abc".into(),
        };
        first.write_info(&info).unwrap();
        assert!(matches!(acquire(&layout).unwrap(), Acquire::Busy));
        assert_eq!(read_info(&layout), Some(info));
        drop(first);
        let Acquire::Acquired(mut again) = acquire(&layout).unwrap() else {
            panic!("the lock must be free after release")
        };
        let next = InstanceInfo {
            pid: 43,
            port: 17381,
            instance_id: "d".into(),
        };
        again.write_info(&next).unwrap();
        drop(again);
        assert_eq!(read_info(&layout), Some(next));
    }

    #[test]
    fn health_answers_are_recognized() {
        let ours = serde_json::json!({"app": "oblik", "instanceId": "x"});
        assert!(is_ours(&ours, "x"));
        assert!(!is_ours(&ours, "y"));
        assert!(!is_ours(&serde_json::json!({"app": "oblik"}), "y"));
        assert!(is_program(&ours));
        let other = serde_json::json!({"status": "ok", "instanceId": "x"});
        assert!(!is_program(&other) && !is_ours(&other, "x"));
    }

    /// The record can be read while the lock file cannot (Windows locks the whole file), and a
    /// copied data directory has no record: the one it carries names the program of the original.
    #[test]
    fn the_record_is_of_its_own_directory() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        assert_eq!(read_info(&layout), None);
        let Acquire::Acquired(mut lock) = acquire(&layout).unwrap() else {
            panic!("the lock of a new directory is free")
        };
        assert_eq!(read_info(&layout), None, "taken, not written yet");
        let info = InstanceInfo {
            pid: 42,
            port: 17380,
            instance_id: "abc".into(),
        };
        lock.write_info(&info).unwrap();
        assert_eq!(read_info(&layout), Some(info.clone()));

        let copy = tempfile::tempdir().unwrap();
        let copied = Layout::new(copy.path());
        std::fs::copy(layout.instance_file(), copied.instance_file()).unwrap();
        assert_eq!(read_info(&copied), None);
        if !cfg!(windows) {
            std::fs::copy(layout.lock_file(), copied.lock_file()).unwrap();
            assert_eq!(read_info(&copied), None);
            // The lock file unread: the copy of the record speaks.
            std::fs::write(layout.lock_file(), b"").unwrap();
            assert_eq!(read_info(&layout), Some(info));
        }
    }

    #[test]
    fn probe_of_a_closed_port_gives_nothing() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        assert!(probe_health(port, Duration::from_millis(300)).is_none());
    }
}
