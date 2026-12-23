//! The key of a set of dimensions is
//! built only by the core from the pairs of a side it decomposed — a module can neither build a
//! set nor make a key of a text, nor put one on a side of an entry: it gives the values
//! (`GlEntry::dr_analytics`, `from_line`) and the core resolves them.
use engine::analytics::DimSetKey;
use engine::gl::GlEntry;

fn forge(e: GlEntry) -> GlEntry {
    let key = DimSetKey::parse("2ac2756040cafea051934f9107f20b42").unwrap();
    let set = engine::analytics::dim_set::DimSet::new([]);
    let mut e = e;
    e.dr_dims = Some(key);
    let _ = set;
    e
}

fn main() {
    let _ = forge;
}
