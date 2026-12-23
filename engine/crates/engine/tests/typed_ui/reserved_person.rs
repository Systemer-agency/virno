//! The names for document parties other than `party(…)` (`person`, `subject`, `side`, …) stay
//! reserved, so a module cannot describe a party in its own way.
use engine::kinds::Employee;
use engine::typed::{DocFields, Ref};

#[derive(DocFields)]
struct Header {
    #[field(label = "Працівник", person)]
    employee: Ref<Employee>,
}

fn main() {}
