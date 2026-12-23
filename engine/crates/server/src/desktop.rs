//! Desktop integration: opening the default browser and revealing a database in the file manager,
//! with the standard tools of each OS and no extra crates.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// No desktop: opening the browser and revealing a database do nothing ([`set_headless`]).
static HEADLESS: AtomicBool = AtomicBool::new(false);

/// Turns the desktop integration off for this process (a server without a desktop, the API
/// examples of `infobase.reveal`): [`open_browser`] and [`reveal`] succeed without starting a
/// program.
pub fn set_headless(headless: bool) {
    HEADLESS.store(headless, Ordering::Relaxed);
}

/// Opens `url` in the default browser. Windows: `explorer.exe "<url>"` (not `cmd /c start`,
/// which needs `&` and `^` escaped); macOS: `open`; Linux: `xdg-open`.
pub fn open_browser(url: &str) -> std::io::Result<()> {
    if HEADLESS.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut cmd = if cfg!(windows) {
        Command::new("explorer.exe")
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    cmd.arg(url);
    spawn_detached(cmd)
}

/// Shows `file` in the file manager: Windows `explorer /select,<file>`, macOS `open -R`,
/// Linux `xdg-open <directory>`.
pub fn reveal(file: &Path) -> std::io::Result<()> {
    if HEADLESS.load(Ordering::Relaxed) {
        return Ok(());
    }
    let cmd = if cfg!(windows) {
        let mut c = Command::new("explorer.exe");
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(file.as_os_str());
        c.arg(arg);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg("-R").arg(file);
        c
    } else {
        let mut c = Command::new("xdg-open");
        // saturate: a file without a parent directory is opened as it is
        c.arg(file.parent().unwrap_or(file));
        c
    };
    spawn_detached(cmd)
}

/// Starts a helper process without its own console window and reaps it in the background.
fn spawn_detached(mut cmd: Command) -> std::io::Result<()> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = cmd.spawn()?;
    // Only reaped: the exit status of a browser or a file manager means nothing here.
    crate::jobs::reap(child);
    Ok(())
}
