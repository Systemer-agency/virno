//! A digest of a text kept with a document (the stamp of a calculation): the identifiers apart.

/// A digest of a text kept in a stamp (FNV-1a, hex), with the identifiers of the objects the text
/// names stored apart, in the clear and in order: the hash covers the text with every UUID replaced
/// by `#`. Two databases with the same objects under different identifiers (one seeded in steps,
/// another seeded in one pass) give the same hash, and their identifiers map onto each other like
/// the rest of the body (a database snapshot names objects by their keys). A change of a named
/// object changes `ids`. At worst, another version of the program produces a different digest, and
/// then the document is computed again.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Digest {
    pub hash: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
}

impl Digest {
    pub fn of(text: &str) -> Digest {
        let bytes = text.as_bytes();
        let mut ids = Vec::new();
        let mut plain = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if is_uuid(&bytes[i..]) {
                ids.push(String::from_utf8_lossy(&bytes[i..i + 36]).into_owned());
                plain.push(b'#');
                i += 36;
            } else {
                plain.push(bytes[i]);
                i += 1;
            }
        }
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in plain {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        Digest {
            hash: format!("{h:016x}"),
            ids,
        }
    }
}

/// Whether `b` starts with a UUID in its text form (`8-4-4-4-12` hexadecimal digits).
fn is_uuid(b: &[u8]) -> bool {
    if b.len() < 36 {
        return false;
    }
    b[..36].iter().enumerate().all(|(i, c)| match i {
        8 | 13 | 18 | 23 => *c == b'-',
        _ => c.is_ascii_hexdigit(),
    })
}
