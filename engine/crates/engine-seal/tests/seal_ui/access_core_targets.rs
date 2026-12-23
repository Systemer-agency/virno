//! A module's contribution targets only the constants of the core. A module cannot make a brick or
//! a role of the core from a string, give its own role every permission (`*` belongs only to
//! «Адміністратор» of the core), name an object without its marker, or take the bricks of every
//! section without naming them.
use engine::access::{CoreBrick, CoreRole, Level, ObjectCode, RoleSeed};

fn targets() {
    let _ = CoreBrick::new("base");
    let _ = CoreRole::new("administrator");
    let _ = ObjectCode::of::<engine::kinds::Counterparty>();
    let _ = RoleSeed::new("shop.all", "Усе", &[]).everything();
    let _ = RoleSeed::new("shop.view", "Перегляд", &[]).every_section(Level::View);
}

fn main() {
    let _ = targets;
}
