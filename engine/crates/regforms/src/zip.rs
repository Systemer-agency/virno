//! A minimal ZIP writer (method «stored», no compression) for packages of several DPS files.
//! Deterministic: the same files and date give the same bytes, so a package downloaded again from
//! the journal is byte-identical to the one exported.

use std::fmt;

use chrono::{Datelike, NaiveDate};

/// Why an archive cannot be written: a size, an offset or a count beyond the fields of ZIP
/// (no ZIP64: 4 GB, 65 535 files), or a date beyond the DOS date.
#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct ZipError(pub String);

impl fmt::Display for ZipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `n` in a field of ZIP of type `T`; `what` names it in the error.
fn field<T: TryFrom<usize>>(n: usize, what: &str) -> Result<T, ZipError> {
    T::try_from(n).map_err(|_| {
        ZipError(format!(
            "Пакет завеликий для архіву ZIP: {what} — {n}, понад межу формату"
        ))
    })
}

fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (i, slot) in (0u32..).zip(t.iter_mut()) {
        let mut c = i;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    t
}

/// CRC-32 (IEEE 802.3), as ZIP requires.
pub fn crc32(data: &[u8]) -> u32 {
    let t = crc_table();
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        // The low byte of `c ^ b` picks the entry.
        let [low, ..] = (c ^ u32::from(b)).to_le_bytes();
        c = t[usize::from(low)] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// The DOS date of ZIP: the year from 1980 (a year outside 1980–2107 is taken as its nearest
/// end), the month, the day.
fn dos_date(d: NaiveDate) -> Result<u16, ZipError> {
    let bad = || ZipError(format!("Дату {d} не можна записати в архів ZIP"));
    let years = u16::try_from((d.year() - 1980).clamp(0, 127)).map_err(|_| bad())?;
    let month = u16::try_from(d.month()).map_err(|_| bad())?;
    let day = u16::try_from(d.day()).map_err(|_| bad())?;
    Ok((years << 9) | (month << 5) | day)
}

/// Writes a ZIP archive of `files` (`(name, bytes)`), every entry dated `date` 00:00. An
/// archive beyond the limits of ZIP without ZIP64 is an error, never a truncated field.
pub fn write(files: &[(String, Vec<u8>)], date: NaiveDate) -> Result<Vec<u8>, ZipError> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let ddate = dos_date(date)?;
    let count: u16 = field(files.len(), "кількість файлів")?;
    for (name, data) in files {
        let offset: u32 = field(out.len(), "зсув файлу")?;
        let crc = crc32(data);
        let size: u32 = field(data.len(), "розмір файлу")?;
        let name_b = name.as_bytes();
        let name_len: u16 = field(name_b.len(), "довжина імені файлу")?;
        let utf8_flag: u16 = if name.is_ascii() { 0 } else { 0x0800 };
        // local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&utf8_flag.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&ddate.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(data);
        // central directory entry
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&utf8_flag.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&ddate.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_b);
    }
    let cd_offset: u32 = field(out.len(), "розмір архіву")?;
    let cd_size: u32 = field(central.len(), "розмір змісту архіву")?;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// Reads the entries of an archive written by [`write`] (tests and the journal).
pub fn read(zip: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let u16_at =
        |p: usize| -> Option<u16> { Some(u16::from_le_bytes(zip.get(p..p + 2)?.try_into().ok()?)) };
    let u32_at =
        |p: usize| -> Option<u32> { Some(u32::from_le_bytes(zip.get(p..p + 4)?.try_into().ok()?)) };
    while u32_at(pos)? == 0x0403_4b50 {
        if u16_at(pos + 8)? != 0 {
            return None;
        }
        let crc = u32_at(pos + 14)?;
        let size = usize::try_from(u32_at(pos + 18)?).ok()?;
        let name_len = usize::from(u16_at(pos + 26)?);
        let extra = usize::from(u16_at(pos + 28)?);
        let name_start = pos + 30;
        let name = String::from_utf8(zip.get(name_start..name_start + name_len)?.to_vec()).ok()?;
        let data_start = name_start + name_len + extra;
        let data = zip.get(data_start..data_start + size)?.to_vec();
        if crc32(&data) != crc {
            return None;
        }
        out.push((name, data));
        pos = data_start + size;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_of_known_string() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn round_trip_and_determinism() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let files = vec![
            ("a.xml".to_string(), b"<a/>".to_vec()),
            ("b.xml".to_string(), vec![0xB2, 0xAF]),
        ];
        let z = write(&files, d).unwrap();
        assert_eq!(z, write(&files, d).unwrap());
        assert_eq!(read(&z).unwrap(), files);
        assert_eq!(&z[..4], b"PK\x03\x04");
    }

    #[test]
    fn beyond_the_limits_of_zip_is_an_error() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let files = vec![("a.xml".to_string(), Vec::new()); 65_536];
        let e = write(&files, d).unwrap_err();
        assert!(e.0.contains("кількість файлів"), "{e}");
        assert!(write(&files[..65_535], d).is_ok());
    }
}
