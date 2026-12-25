//! The data directory of the server: disposable, emptied at every start.

use std::path::Path;

use server::paths::Layout;

/// The file that says «everything here may be deleted». A directory gets it only while it holds no
/// database, so the real databases of a server started here by mistake are never touched.
const MARK: &str = "disposable-demo-data";

/// Empties the data directory: the databases, their copies and the catalog of the last run.
pub fn empty(layout: &Layout) -> Result<(), String> {
    let mark = layout.root().join(MARK);
    let catalog = layout.catalog_file();
    if !mark.is_file() {
        if catalog.exists() || holds_something(&layout.bases_dir())? {
            return Err(format!(
                "Тека даних {} містить бази, а сервер демо стирає свою теку під час кожного запуску. Вкажіть йому порожню теку",
                server::paths::display_path(layout.root())
            ));
        }
        std::fs::write(&mark, "virno-demo\n").map_err(|e| problem(&mark, &e))?;
    }
    for dir in [
        layout.bases_dir(),
        layout.backups_root(),
        layout.trash_dir(),
        samples_dir(layout),
    ] {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(problem(&dir, &e)),
        }
    }
    for suffix in ["", "-wal", "-shm"] {
        let mut file = catalog.as_os_str().to_owned();
        file.push(suffix);
        let file = std::path::PathBuf::from(file);
        match std::fs::remove_file(&file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(problem(&file, &e)),
        }
    }
    layout.create().map_err(|e| problem(layout.root(), &e))
}

/// The folder of the files the copies are made from.
pub fn samples_dir(layout: &Layout) -> std::path::PathBuf {
    layout.root().join("samples")
}

fn holds_something(dir: &Path) -> Result<bool, String> {
    match std::fs::read_dir(dir) {
        Ok(mut entries) => Ok(entries.next().is_some()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(problem(dir, &e)),
    }
}

fn problem(path: &Path, e: &std::io::Error) -> String {
    format!(
        "Теку даних демо не підготовлено, {}: {e}",
        server::paths::display_path(path)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_empties_its_own_folder_only() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        empty(&layout).unwrap();
        // the next start: the databases of the last run go
        std::fs::create_dir_all(layout.base_dir("a-1")).unwrap();
        std::fs::write(layout.base_file("a-1"), "x").unwrap();
        std::fs::write(layout.catalog_file(), "x").unwrap();
        empty(&layout).unwrap();
        assert!(!layout.base_dir("a-1").exists());
        assert!(!layout.catalog_file().exists());
        assert!(layout.bases_dir().is_dir());
    }

    #[test]
    fn the_databases_of_another_server_stop_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        std::fs::create_dir_all(layout.base_dir("client-1")).unwrap();
        std::fs::write(layout.base_file("client-1"), "books").unwrap();
        let refused = empty(&layout).unwrap_err();
        assert!(refused.contains("містить бази"), "{refused}");
        assert!(layout.base_file("client-1").is_file());
        // a catalog alone, with its databases elsewhere
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        std::fs::write(layout.catalog_file(), "x").unwrap();
        assert!(empty(&layout).is_err());
        assert!(layout.catalog_file().is_file());
    }
}
