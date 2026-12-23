//! The portable mode (`engine/docs/help/19-admin.md` «Портативний режим»): a copy of the program
//! that keeps all its data in a folder next to itself (on a flash drive or in a shared disk folder)
//! and leaves nothing in the OS user's folders.
//!
//! A [`CONFIG_FILE`] file next to the executable switches the mode on. Without it the program uses
//! its usual folders (`crate::paths`). With it the data directory is the file's `dataDir`, relative
//! to the executable's folder, [`DEFAULT_DATA_DIR`] by default:
//!
//! ```json
//! {"dataDir": "chekchek-data"}
//! ```
//!
//! Why JSON: both programs read it with what they already have (`serde_json` here, `dart:convert`
//! in the desktop window `chekchek`, which reads the same file: `engine/app/lib/core/portable/`), with
//! no new dependency on either side. An empty file means the defaults, so creating an empty file is
//! enough to switch the mode on. A UTF-8 byte order mark (which Windows Notepad may write) is
//! skipped.
//!
//! Why `chekchek-data` and not `data`: `data/` next to the executables is the program itself (the
//! files of the Flutter window, the demo images of `crate::demo_image`, the data packs), replaced
//! as a whole by a new version, while the user's data must survive copying a new version over the
//! old one.
//!
//! A file that cannot be read, is not JSON, has an unknown key (a typo must not send the data to
//! the user's folder) or has a path that is neither absolute nor relative to the program folder
//! (`~/…`, and `\…` and `C:…` of Windows) stops startup with a message: a portable copy that
//! silently writes elsewhere is the failure this mode exists to prevent.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::paths::Os;

/// The name of the file that switches the portable mode on, next to the executable.
pub const CONFIG_FILE: &str = "chekchek.portable.json";
/// The data directory of the portable mode when the file does not name one, relative to the
/// folder of the executable.
pub const DEFAULT_DATA_DIR: &str = "chekchek-data";

/// The content of [`CONFIG_FILE`] with the default data directory, for the messages.
const EXAMPLE: &str = r#"{"dataDir": "chekchek-data"}"#;

/// A portable copy: its configuration file and the data directory it gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Portable {
    /// The file [`CONFIG_FILE`] that switched the mode on.
    pub config: PathBuf,
    /// The data directory (absolute when the folder of the program is).
    pub data_dir: PathBuf,
}

/// The content of [`CONFIG_FILE`].
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConfigFile {
    /// The data directory: absolute, or relative to the folder of the executable.
    data_dir: Option<String>,
}

/// The portable configuration next to this process's executable; `None` if this is not a portable
/// copy.
pub fn of_current_exe() -> Result<Option<Portable>, String> {
    // saturate: if the OS cannot report the executable's path, there is no file next to it to read;
    // the program then uses the user's folders, as without the file
    let Some(exe) = std::env::current_exe().ok() else {
        return Ok(None);
    };
    match exe.parent() {
        Some(dir) => next_to(dir, Os::current()),
        None => Ok(None),
    }
}

/// The portable configuration in `dir` (the executable's folder) on `os`; `None` if there is no
/// [`CONFIG_FILE`].
pub fn next_to(dir: &Path, os: Os) -> Result<Option<Portable>, String> {
    let config = dir.join(CONFIG_FILE);
    let bytes = match std::fs::read(&config) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(broken(&config, &e.to_string())),
    };
    let data_dir = parse(&bytes, dir, os).map_err(|why| broken(&config, &why))?;
    Ok(Some(Portable { config, data_dir }))
}

/// The message for a configuration file that stops startup.
fn broken(config: &Path, why: &str) -> String {
    format!(
        "Файл портативного режиму {} не прочитано: {why}. Виправте його (приклад вмісту: \
         {EXAMPLE}) або видаліть, щоб програма зберігала дані в теці користувача",
        config.display()
    )
}

/// The data directory of the content `bytes` of [`CONFIG_FILE`] in the folder `dir` on `os`.
pub fn parse(bytes: &[u8], dir: &Path, os: Os) -> Result<PathBuf, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "файл не в кодуванні UTF-8 (збережіть його як UTF-8)".to_string())?;
    let text = match text.strip_prefix('\u{feff}') {
        Some(rest) => rest,
        None => text,
    };
    let file = if text.trim().is_empty() {
        ConfigFile::default()
    } else {
        serde_json::from_str::<ConfigFile>(text).map_err(|e| format!("це не JSON ({e})"))?
    };
    match file.data_dir {
        Some(d) => resolve(dir, d.trim(), os),
        None => resolve(dir, DEFAULT_DATA_DIR, os),
    }
}

/// How a path of the configuration reads on an OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Absolute,
    /// Relative to the folder of the program.
    Relative,
    /// Something the program would read differently from what the user may mean.
    Ambiguous(&'static str),
}

/// [`Kind`] of `text` on `os`, by the text alone: a Windows path is classified on Linux as on
/// Windows (the tests run on Linux).
fn classify(text: &str, os: Os) -> Kind {
    if text.starts_with('~') {
        return Kind::Ambiguous("«~» не розкривається в домашню теку: вкажіть повний шлях");
    }
    match os {
        Os::Windows => {
            let b = text.as_bytes();
            let sep = |c: u8| c == b'\\' || c == b'/';
            let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
            if drive && b.get(2).is_some_and(|&c| sep(c)) {
                Kind::Absolute
            } else if b.len() >= 2 && sep(b[0]) && sep(b[1]) {
                // \\server\share, \\?\C:\…
                Kind::Absolute
            } else if b.first().is_some_and(|&c| sep(c)) {
                Kind::Ambiguous(
                    "шлях від кореня поточного диска: вкажіть диск (D:\\…) або шлях відносно теки програми",
                )
            } else if drive {
                Kind::Ambiguous(
                    "шлях відносно поточної теки диска: вкажіть повний шлях (D:\\…) або шлях відносно теки програми",
                )
            } else {
                Kind::Relative
            }
        }
        Os::Linux | Os::MacOs => {
            if text.starts_with('/') {
                Kind::Absolute
            } else {
                Kind::Relative
            }
        }
    }
}

/// Resolves the data directory from the configuration `text` in folder `dir` on `os`.
fn resolve(dir: &Path, text: &str, os: Os) -> Result<PathBuf, String> {
    if text.is_empty() {
        return Err("шлях до теки даних порожній".into());
    }
    match classify(text, os) {
        Kind::Absolute => Ok(PathBuf::from(text)),
        Kind::Relative => Ok(dir.join(text)),
        Kind::Ambiguous(why) => Err(format!("шлях до теки даних «{text}»: {why}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data_dir(content: &str, os: Os) -> Result<PathBuf, String> {
        parse(content.as_bytes(), Path::new("/media/stick/chekchek"), os)
    }

    /// An empty file switches the mode on with the defaults; `dataDir` relative to the folder
    /// of the program, or absolute.
    #[test]
    fn the_data_directory_of_the_file() {
        let def = PathBuf::from("/media/stick/chekchek/chekchek-data");
        assert_eq!(data_dir("", Os::Linux).unwrap(), def);
        assert_eq!(data_dir(" \n", Os::Linux).unwrap(), def);
        assert_eq!(data_dir("{}", Os::Linux).unwrap(), def);
        // The example of the messages is the default.
        assert_eq!(data_dir(EXAMPLE, Os::Linux).unwrap(), def);
        // Windows Notepad may start a UTF-8 file with a byte order mark
        assert_eq!(data_dir("\u{feff}{}", Os::Linux).unwrap(), def);
        assert_eq!(
            data_dir(r#"{"dataDir": "дані"}"#, Os::Linux).unwrap(),
            PathBuf::from("/media/stick/chekchek/дані")
        );
        assert_eq!(
            data_dir(r#"{"dataDir": "../chekchek-data"}"#, Os::Linux).unwrap(),
            PathBuf::from("/media/stick/chekchek/../chekchek-data")
        );
        assert_eq!(
            data_dir(r#"{"dataDir": " /srv/oblik "}"#, Os::Linux).unwrap(),
            PathBuf::from("/srv/oblik")
        );
    }

    /// What stops the start: not JSON, an unknown key (a typo), an empty or an ambiguous path,
    /// not UTF-8 (Notepad's «Unicode» is UTF-16).
    #[test]
    fn a_file_that_cannot_be_read_stops_the_start() {
        for (content, words) in [
            ("{", "це не JSON"),
            (r#"{"datadir": "x"}"#, "unknown field `datadir`"),
            (r#"{"dataDir": 5}"#, "це не JSON"),
            (r#"{"dataDir": "  "}"#, "шлях до теки даних порожній"),
            (r#"{"dataDir": "~/oblik"}"#, "«~» не розкривається"),
        ] {
            let e = data_dir(content, Os::Linux).unwrap_err();
            assert!(e.contains(words), "{content}: {e}");
        }
        let utf16 = [0xFF, 0xFE, b'{', 0, b'}', 0];
        let e = parse(&utf16, Path::new("/x"), Os::Linux).unwrap_err();
        assert!(e.contains("UTF-8"), "{e}");
    }

    /// Windows paths are read as Windows reads them, whatever OS the tests run on.
    #[test]
    fn windows_paths() {
        assert_eq!(classify(r"D:\Облік\дані", Os::Windows), Kind::Absolute);
        assert_eq!(classify("D:/oblik", Os::Windows), Kind::Absolute);
        assert_eq!(classify(r"\\nas\share\oblik", Os::Windows), Kind::Absolute);
        assert_eq!(classify(r"\\?\D:\oblik", Os::Windows), Kind::Absolute);
        assert_eq!(classify("chekchek-data", Os::Windows), Kind::Relative);
        assert_eq!(classify(r"..\chekchek-data", Os::Windows), Kind::Relative);
        assert!(matches!(
            classify(r"\oblik", Os::Windows),
            Kind::Ambiguous(w) if w.contains("кореня")
        ));
        assert!(matches!(
            classify("D:oblik", Os::Windows),
            Kind::Ambiguous(w) if w.contains("поточної теки")
        ));
        // A Linux absolute path is ambiguous on Windows (relative to the current drive).
        assert_eq!(classify("/srv/oblik", Os::Linux), Kind::Absolute);
        assert!(matches!(
            classify("/srv/oblik", Os::Windows),
            Kind::Ambiguous(_)
        ));
    }

    /// With no file it is not portable; with a file, a relative `dataDir` is resolved against its
    /// folder; a broken file is named in the message.
    #[test]
    fn the_file_next_to_the_program() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(next_to(dir.path(), Os::current()).unwrap(), None);
        std::fs::write(dir.path().join(CONFIG_FILE), "").unwrap();
        assert_eq!(
            next_to(dir.path(), Os::current()).unwrap(),
            Some(Portable {
                config: dir.path().join(CONFIG_FILE),
                data_dir: dir.path().join(DEFAULT_DATA_DIR),
            })
        );
        std::fs::write(dir.path().join(CONFIG_FILE), "{\"dataDir\":").unwrap();
        let e = next_to(dir.path(), Os::current()).unwrap_err();
        assert!(
            e.contains(CONFIG_FILE) && e.contains(EXAMPLE) && e.contains("видаліть"),
            "{e}"
        );
    }
}
