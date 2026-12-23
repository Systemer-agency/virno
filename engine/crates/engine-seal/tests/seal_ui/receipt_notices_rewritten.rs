//! The warnings of a receipt of a command are read, not
//! rewritten: a module cannot reach the messages inside `engine::usecase::Notices` to put a text
//! without a code among them (a file of its own: rustc reports a private field only when the file
//! has no error of types).
fn rewrite(n: &mut engine::usecase::Notices) {
    n.0 = Default::default();
}

fn main() {
    let _ = rewrite;
}
