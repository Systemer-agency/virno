//! Posting, the checks and the fills of a type, the
//! hooks of the extensions and the methods of the points are the same for every user — the reads
//! of posting have no view of the permissions of the caller.
use engine::PostingReads;

fn posting(r: &dyn PostingReads) {
    let _ = r.access();
}

fn main() {
    let _ = posting;
}
