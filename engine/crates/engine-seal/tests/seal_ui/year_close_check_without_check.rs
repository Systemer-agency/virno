//! A year-closing check has to implement the check itself: `engine::closing::YearCloseCheck::check`
//! has no default. With a separate flag (`checks_year`), a contributor that forgot it would
//! silently never run.
struct Check;

impl engine::closing::YearCloseCheck for Check {}

fn main() {
    let _ = Check;
}
