//! `cargo xtask web-compress <dir>`: the compressed copies of the web client. Beside every text,
//! wasm and font file of a client build it writes `<file>.br` and `<file>.gz` at the highest
//! levels, so `ledgerd` sends ready copies (`engine/crates/server/src/web.rs`) and a release binary
//! embeds them in place of the files (`engine/crates/server/build.rs`, `web_embed`).
//!
//! Without the copies the server compresses each file itself for the first browser after every
//! start, at a level a slow computer can afford: `main.dart.wasm` then takes a third more bytes
//! than here. The step runs once, in `make build-web`.
//!
//! A copy that is not older than its file is kept, so a second run costs nothing. The files the
//! binary never embeds (`*.symbols`) get no copies.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::time::SystemTime;

/// A shorter file is sent as it is (`compress::MIN_BYTES` of the server).
const MIN_BYTES: u64 = 2 * 1024;

/// The kinds of files that get smaller (`web::compressible` of the server).
const KINDS: &[&str] = &[
    "html", "htm", "js", "mjs", "json", "wasm", "css", "svg", "ttf", "otf", "md", "txt", "map",
    "frag", "vert",
];

/// The highest quality and the largest standard window: the copies are made once per build.
const BROTLI_QUALITY: u32 = 11;
const BROTLI_WINDOW: u32 = 24;

pub fn run(args: &[String]) -> Result<ExitCode, String> {
    let [dir] = args else {
        return Err("web-compress: give the folder of the web build".into());
    };
    let dir = Path::new(dir);
    if !dir.join("index.html").is_file() {
        return Err(format!(
            "web-compress: {} is not a web build (no index.html)",
            dir.display()
        ));
    }
    let mut files = Vec::new();
    list(dir, &mut files)?;
    // The largest first: the threads end at about the same time.
    files.sort_by_key(|(_, len)| std::cmp::Reverse(*len));
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let queue = Mutex::new(files.into_iter());
    let done = Mutex::new(Totals::default());
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| -> Result<(), String> {
                    loop {
                        let next = queue.lock().expect("the queue of the files").next();
                        let Some((path, len)) = next else {
                            return Ok(());
                        };
                        let copies = copies_of(&path)?;
                        let mut done = done.lock().expect("the totals");
                        done.files += 1;
                        done.bytes += len;
                        done.br += copies.0;
                        done.gz += copies.1;
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .try_for_each(|w| w.join().expect("a compressing thread"))
    })?;
    let Totals {
        files,
        bytes,
        br,
        gz,
    } = done.into_inner().expect("the totals");
    println!("==> web-compress: {files} files, {bytes} bytes: {br} in .br, {gz} in .gz");
    Ok(ExitCode::SUCCESS)
}

#[derive(Default)]
struct Totals {
    files: usize,
    bytes: u64,
    br: u64,
    gz: u64,
}

/// Whether a file named `name` of `len` bytes gets copies.
fn compressed(name: &str, len: u64) -> bool {
    len >= MIN_BYTES
        && name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| KINDS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// The files under `dir` that get copies, with their sizes.
fn list(dir: &Path, out: &mut Vec<(PathBuf, u64)>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("web-compress: {}: {e}", dir.display());
    for entry in std::fs::read_dir(dir).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let meta = entry.metadata().map_err(failed)?;
        if meta.is_dir() {
            list(&entry.path(), out)?;
        } else if compressed(&entry.file_name().to_string_lossy(), meta.len()) {
            out.push((entry.path(), meta.len()));
        }
    }
    Ok(())
}

/// Makes the copies of `path` that are missing or older than the file; returns the sizes of its
/// `.br` and `.gz`.
fn copies_of(path: &Path) -> Result<(u64, u64), String> {
    let failed = |e: std::io::Error| format!("web-compress: {}: {e}", path.display());
    let changed = modified(path).ok_or_else(|| format!("{}: no time", path.display()))?;
    let copy = |ext: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(".");
        name.push(ext);
        PathBuf::from(name)
    };
    let (br, gz) = (copy("br"), copy("gz"));
    let fresh = |copy: &Path| modified(copy).is_some_and(|t| t >= changed);
    if !(fresh(&br) && fresh(&gz)) {
        let data = std::fs::read(path).map_err(failed)?;
        std::fs::write(&br, brotli(&data).map_err(failed)?).map_err(failed)?;
        std::fs::write(&gz, gzip(&data).map_err(failed)?).map_err(failed)?;
    }
    let size = |copy: &Path| std::fs::metadata(copy).map(|m| m.len()).map_err(failed);
    Ok((size(&br)?, size(&gz)?))
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn brotli(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut w = brotli::CompressorWriter::new(Vec::new(), 1 << 16, BROTLI_QUALITY, BROTLI_WINDOW);
    w.write_all(data)?;
    // `into_inner` finishes the stream.
    Ok(w.into_inner())
}

fn gzip(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut w = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    w.write_all(data)?;
    w.finish()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    /// A fresh folder of this test in the temporary folder of the system.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("web-compress-{name}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
        std::fs::create_dir_all(dir.join("canvaskit")).unwrap();
        dir
    }

    #[test]
    fn the_copies_unpack_to_the_file_and_only_compressible_files_have_them() {
        let dir = folder("copies");
        let text = "проводка Дт 361 Кт 702; ".repeat(500);
        std::fs::write(dir.join("index.html"), &text).unwrap();
        std::fs::write(dir.join("canvaskit/skwasm.wasm"), &text).unwrap();
        std::fs::write(dir.join("canvaskit/skwasm.js.symbols"), &text).unwrap();
        std::fs::write(dir.join("version.json"), "{}").unwrap();
        run(&[dir.display().to_string()]).unwrap();

        let mut br = String::new();
        brotli::Decompressor::new(
            std::fs::File::open(dir.join("index.html.br")).unwrap(),
            4096,
        )
        .read_to_string(&mut br)
        .unwrap();
        assert_eq!(br, text);
        let mut gz = String::new();
        flate2::read::GzDecoder::new(
            std::fs::File::open(dir.join("canvaskit/skwasm.wasm.gz")).unwrap(),
        )
        .read_to_string(&mut gz)
        .unwrap();
        assert_eq!(gz, text);
        // Not embedded, or too short to gain anything.
        assert!(!dir.join("canvaskit/skwasm.js.symbols.br").exists());
        assert!(!dir.join("version.json.gz").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_fresh_copy_is_kept_and_a_stale_one_is_made_again() {
        let dir = folder("fresh");
        let file = dir.join("index.html");
        std::fs::write(&file, "а".repeat(4000)).unwrap();
        let args = [dir.display().to_string()];
        run(&args).unwrap();
        // A copy that is not older than its file stays, whatever it holds.
        std::fs::write(dir.join("index.html.br"), "kept").unwrap();
        run(&args).unwrap();
        assert_eq!(std::fs::read(dir.join("index.html.br")).unwrap(), b"kept");

        let later = SystemTime::now() + std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(later)
            .unwrap();
        run(&args).unwrap();
        assert_ne!(std::fs::read(dir.join("index.html.br")).unwrap(), b"kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_without_a_client_is_refused() {
        let dir = folder("none");
        assert!(run(&[dir.display().to_string()]).is_err());
        assert!(run(&[]).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
