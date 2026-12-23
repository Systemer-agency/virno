//! The permit to withdraw an object is made
//! only by the rule of withdrawal (`engine::platform::withdraw::document` / `card`, which return an
//! error when the rule refuses). A module neither names nor builds one, so no write withdraws an
//! object past the rule.
use engine::platform::withdraw::Permit;

fn forge() -> Permit {
    Permit(())
}

fn main() {
    let _ = forge;
}
