//! The journal of a new database starts with the creation of the database by «Система». A database
//! from a version before users and the operation journal has an older format epoch and is rejected
//! (`store::check_format`), not converted.

use engine::testing::TestApp;
use pretty_assertions::assert_eq;

#[test]
fn a_new_base_has_no_legacy_operation() {
    let t = TestApp::new();
    let (method, title): (String, String) = t
        .conn
        .query_row(
            "SELECT method, title FROM pri_core_audit_operations WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (method.as_str(), title.as_str()),
        ("migrate", "Створено базу")
    );
}
