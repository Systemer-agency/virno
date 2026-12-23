//! The warnings of a command receipt (`engine::usecase::Notices`) are made only of notices of a
//! catalogue (`From<notice::Notices>`, `FromIterator<Notice>`). A module cannot put a text without
//! a code into them: the field is private. The errors of a command and the reasons it skipped a row
//! are `engine::usecase::Messages`.
fn by_hand() -> engine::usecase::Notices {
    engine::usecase::Notices(Default::default())
}

fn main() {
    let _ = by_hand;
}
