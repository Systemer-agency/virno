//! A catalogue is written with `engine::notices!`: the trait needs the seal that the macro
//! implements. The seal itself is a hidden public trait (a macro of another crate has to name it);
//! the test of the catalogue rejects an `impl` of it written by hand
//! (`notices_catalogue::no_catalogue_is_written_by_hand`).
use engine::notice::{NoticeCatalog, NoticeSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mine {
    A,
}

impl NoticeCatalog for Mine {
    const ALL: &'static [Self] = &[Mine::A];
    fn code(self) -> &'static str {
        "demo.a"
    }
    fn spec(self) -> NoticeSpec {
        unimplemented!()
    }
}

fn main() {}
