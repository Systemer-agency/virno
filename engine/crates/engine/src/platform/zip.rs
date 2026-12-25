//! The only reader of ZIP containers: an XLSX workbook, an archive of tax invoices from the
//! Електронний кабінет or M.E.Doc. A 24 MB container can unpack into gigabytes (a «zip bomb»), and
//! reading it whole would consume the memory of the process that serves every database. So a
//! container is opened only with [`read_zip`], and every part is read within [`Limits`] (the number
//! of parts, the size of one part and of all of them, the compression ratio of a part and of the
//! whole container), checked against the bytes actually unpacked, not the sizes the container
//! declares. `zip::ZipArchive::new` is a disallowed method of the workspace (`clippy.toml`): only
//! this module opens a container.

use std::io::{Cursor, Read as _};

/// The limits for one container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Parts of the container.
    pub entries: usize,
    /// Unpacked bytes of one part.
    pub entry_bytes: u64,
    /// Unpacked bytes of all the reads of parts: a part read twice counts twice, and one that was
    /// refused counts too.
    pub total_bytes: u64,
    /// Unpacked bytes per packed byte: of a part of [`Limits::ratio_from`] bytes and more, and of
    /// everything read from the container once that is as much, so many small parts do not get past
    /// it.
    pub ratio: u64,
    /// The unpacked bytes from which the compression ratio is checked.
    pub ratio_from: u64,
}

const MIB: u64 = 1024 * 1024;

impl Limits {
    /// An XLSX workbook (`mod-migration::read::limits`).
    pub const XLSX: Limits = Limits {
        entries: 1000,
        entry_bytes: 100 * MIB,
        total_bytes: 200 * MIB,
        ratio: 200,
        ratio_from: MIB,
    };
    /// An archive of tax invoices: the byte limits of [`Limits::XLSX`], but more parts, because a
    /// large company's monthly archive holds thousands of small XML files.
    pub const TAX_INVOICES: Limits = Limits {
        entries: 20_000,
        ..Limits::XLSX
    };
}

/// Why a container is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ZipError {
    /// Not a ZIP, or a damaged one.
    #[error("архів ZIP пошкоджений")]
    Corrupt,
    /// A part is encrypted.
    #[error("архів ZIP зашифрований")]
    Encrypted,
    /// The container is over its [`Limits`].
    #[error("архів ZIP завеликий: розпакований він перевищує допустимі межі")]
    TooLarge,
}

/// An open container: its parts are read within the [`Limits`] it was opened with.
pub struct ZipReader<'a> {
    zip: ::zip::ZipArchive<Cursor<&'a [u8]>>,
    limits: Limits,
    /// The bytes of the container itself.
    packed: u64,
    /// The bytes unpacked by every read so far.
    total: u64,
}

/// Opens the container of `bytes` within `limits`: refused when it is not a ZIP or has more
/// parts than allowed.
pub fn read_zip(bytes: &[u8], limits: Limits) -> Result<ZipReader<'_>, ZipError> {
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that opens a ZIP container: every part is read within Limits"
    )]
    let zip = ::zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| ZipError::Corrupt)?;
    if zip.len() > limits.entries {
        return Err(ZipError::TooLarge);
    }
    Ok(ZipReader {
        zip,
        limits,
        packed: u64::try_from(bytes.len()).map_err(|_| ZipError::TooLarge)?,
        total: 0,
    })
}

impl ZipReader<'_> {
    /// The number of parts.
    pub fn len(&self) -> usize {
        self.zip.len()
    }

    /// Whether the container has no parts.
    pub fn is_empty(&self) -> bool {
        self.zip.len() == 0
    }

    /// Whether the container has the part `name`.
    pub fn has(&self, name: &str) -> bool {
        self.zip.index_for_name(name).is_some()
    }

    /// The part `name`, unpacked; `None` when there is none (or the name climbs out of the
    /// container: `..`, a leading `/`).
    pub fn part(&mut self, name: &str) -> Result<Option<Vec<u8>>, ZipError> {
        if name.split('/').any(|p| p == "..") || name.starts_with('/') {
            return Ok(None);
        }
        let Some(index) = self.zip.index_for_name(name) else {
            return Ok(None);
        };
        Ok(self.entry(index)?.map(|(_, bytes)| bytes))
    }

    /// The part number `index`: its name and its bytes; `None` for a directory.
    pub fn entry(&mut self, index: usize) -> Result<Option<(String, Vec<u8>)>, ZipError> {
        let file = self.zip.by_index(index).map_err(|_| ZipError::Corrupt)?;
        if file.encrypted() {
            return Err(ZipError::Encrypted);
        }
        if file.is_dir() {
            return Ok(None);
        }
        let name = file.name().map_err(|_| ZipError::Corrupt)?.to_string();
        let compressed = file.compressed_size();
        // Never more than the remaining limits, regardless of what the container declares.
        let room = self
            .limits
            .entry_bytes
            .min(self.limits.total_bytes.saturating_sub(self.total));
        let mut out = Vec::new();
        let read = file.take(room.saturating_add(1)).read_to_end(&mut out);
        let n = u64::try_from(out.len()).map_err(|_| ZipError::TooLarge)?;
        // Counted before anything is refused: the bytes of a damaged part were unpacked too.
        self.total = self.total.saturating_add(n);
        read.map_err(|_| ZipError::Corrupt)?;
        if n > room || self.over_ratio(n, compressed) || self.over_ratio(self.total, self.packed) {
            return Err(ZipError::TooLarge);
        }
        Ok(Some((name, out)))
    }

    /// Whether `unpacked` bytes are too many for `packed` ones ([`Limits::ratio`]).
    fn over_ratio(&self, unpacked: u64, packed: u64) -> bool {
        unpacked >= self.limits.ratio_from && unpacked > packed.saturating_mul(self.limits.ratio)
    }

    /// Every file in the container (no directories), in container order.
    pub fn files(mut self) -> Result<Vec<(String, Vec<u8>)>, ZipError> {
        let mut out = Vec::new();
        for i in 0..self.zip.len() {
            if let Some(file) = self.entry(i)? {
                out.push(file);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    /// A ZIP of `files` (Deflate).
    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = ::zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = ::zip::write::SimpleFileOptions::default()
            .compression_method(::zip::CompressionMethod::Deflated);
        for (name, bytes) in files {
            w.start_file(*name, opts).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn a_container_within_its_limits_is_read() {
        let bytes = zip_of(&[("a.xml", b"<a/>"), ("b/c.xml", b"<c/>")]);
        let mut z = read_zip(&bytes, Limits::XLSX).unwrap();
        assert_eq!(z.len(), 2);
        assert!(z.has("b/c.xml"));
        assert_eq!(z.part("a.xml").unwrap().unwrap(), b"<a/>");
        // A name that climbs out of the container.
        let climbing = ["..", "a.xml"].join("/");
        assert_eq!(z.part(&climbing).unwrap(), None);
        assert_eq!(z.part("none.xml").unwrap(), None);
        let files = read_zip(&bytes, Limits::XLSX).unwrap().files().unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[1].0, "b/c.xml");
    }

    /// 64 MB of zeros pack into ≈ 64 KB and unpack over the ratio limit; the container is rejected
    /// on the bytes read, not on the size it declares.
    #[test]
    fn a_zip_bomb_is_refused() {
        let zeros = vec![0u8; 64 * 1024 * 1024];
        let bomb = zip_of(&[("bomb.xml", &zeros)]);
        assert!(bomb.len() < 1024 * 1024, "{}", bomb.len());
        let e = read_zip(&bomb, Limits::TAX_INVOICES)
            .unwrap()
            .files()
            .unwrap_err();
        assert_eq!(e, ZipError::TooLarge);
        // Over a part's byte limit, regardless of the ratio.
        let tight = Limits {
            entry_bytes: 10,
            ..Limits::XLSX
        };
        let eleven = zip_of(&[("a.xml", &[b'x'; 11])]);
        let mut z = read_zip(&eleven, tight).unwrap();
        assert_eq!(z.part("a.xml").unwrap_err(), ZipError::TooLarge);
        // Over the bytes of all the parts.
        let total = Limits {
            total_bytes: 15,
            ..Limits::XLSX
        };
        let two = zip_of(&[("a.xml", &[b'x'; 10]), ("b.xml", &[b'y'; 10])]);
        assert_eq!(
            read_zip(&two, total).unwrap().files().unwrap_err(),
            ZipError::TooLarge
        );
    }

    #[test]
    fn too_many_parts_or_no_zip_are_refused() {
        let few = Limits {
            entries: 1,
            ..Limits::XLSX
        };
        let two = zip_of(&[("a", b"1"), ("b", b"2")]);
        assert_eq!(read_zip(&two, few).err(), Some(ZipError::TooLarge));
        assert_eq!(
            read_zip(b"PK\x03\x04 not a zip", Limits::XLSX).err(),
            Some(ZipError::Corrupt)
        );
    }

    /// Parts below [`Limits::ratio_from`] do not get past the ratio together: 20 parts of 900 KiB
    /// of zeros are 18 MiB from a container of some 20 KiB.
    #[test]
    fn many_small_parts_of_a_bomb_are_refused() {
        let zeros = vec![0u8; 900 * 1024];
        let names: Vec<String> = (0..20).map(|i| format!("{i}.xml")).collect();
        let parts: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &zeros[..])).collect();
        let bomb = zip_of(&parts);
        assert_eq!(
            read_zip(&bomb, Limits::XLSX).unwrap().files().unwrap_err(),
            ZipError::TooLarge
        );
        // One part read again and again counts every time.
        let one = zip_of(&parts[..1]);
        let mut z = read_zip(&one, Limits::XLSX).unwrap();
        assert!(z.part("0.xml").is_ok());
        assert_eq!(z.part("0.xml").unwrap_err(), ZipError::TooLarge);
    }

    /// The bytes of a refused part are unpacked bytes too.
    #[test]
    fn a_refused_part_counts_in_the_total() {
        let limits = Limits {
            total_bytes: 1500,
            ratio: 2,
            ratio_from: 1000,
            ..Limits::XLSX
        };
        let noise: Vec<u8> = (0u8..=255).cycle().take(600).collect();
        let bytes = zip_of(&[("zeros.xml", &[0u8; 1000]), ("noise.xml", &noise)]);
        let mut z = read_zip(&bytes, limits).unwrap();
        assert_eq!(z.part("zeros.xml").unwrap_err(), ZipError::TooLarge);
        assert_eq!(z.part("noise.xml").unwrap_err(), ZipError::TooLarge);
        assert!(
            read_zip(&bytes, limits)
                .unwrap()
                .part("noise.xml")
                .unwrap()
                .is_some()
        );
    }
}
