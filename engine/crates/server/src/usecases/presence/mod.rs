//! The labels of the objects sessions have open, for `session.list`. The method `presence.set`
//! itself belongs to the engine (`engine::platform::presence`), which keeps the marks, each with a
//! TTL, in the memory of the process.

use engine::App;
use engine::audit::AuditEntity;
use rusqlite::Connection;

/// The label of an object of the presence (`document:<id>`, `catalog:<id>`):
/// «Реалізація товарів і послуг РН-000012 від 20.01.2026», «Контрагенти: ТОВ «Альфа»»; empty
/// when the object is gone.
pub fn object_label(app: &App, conn: &Connection, object: &str) -> String {
    let Some((entity, id)) = object.split_once(':') else {
        return String::new();
    };
    let entity = match entity {
        "document" => AuditEntity::Document,
        "catalog" => AuditEntity::Catalog,
        _ => return String::new(),
    };
    engine::ReadCtx::new(app, conn)
        .object_label(entity.code(), id)
        .map(|(_, label, _, _)| label)
        // saturate: an object without a label has an empty one in the presence list
        .unwrap_or_default()
}
