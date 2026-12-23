//! A key and the proof made of it are for one call —
//! neither is cloned, copied or made by default, so one checked call cannot open a handler twice
//! or a key be had without a check.
use engine::platform::api::access::key::Key;
use engine::usecase::Granted;

fn twice(key: Key<'_>) {
    let again = key.clone();
    let _ = (key, again);
}

fn copied(key: Key<'_>) {
    let first = key;
    let second = key;
    let _ = (first, second);
}

fn by_default() -> Key<'static> {
    Key::default()
}

fn proof_twice(granted: Granted<'_>) {
    let _ = granted.clone();
}

fn main() {
    let _ = (twice, copied, by_default, proof_twice);
}
