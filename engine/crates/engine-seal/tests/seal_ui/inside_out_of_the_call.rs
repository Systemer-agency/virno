//! The mark of a context inside a checked call lasts only for that call. `Granted::run` gives it to
//! a body that is generic over its lifetime, so it can be neither returned nor kept outside the
//! call.
use engine::usecase::Granted;

fn returned(granted: Granted<'_>) {
    let inside = granted.run(|inside, _call| inside);
    let _ = inside;
}

fn kept(granted: Granted<'_>) {
    let mut kept = None;
    granted.run(|inside, _call| kept = Some(inside));
    let _ = kept;
}

fn main() {
    let _ = (returned, kept);
}
