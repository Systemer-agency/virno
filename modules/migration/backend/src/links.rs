//! Links from the rows of the files to the objects of the database: a repeated migration finds an
//! object by its link even if its name has changed in the database since.

use std::collections::HashMap;

use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Ref;
use rusqlite::params;

/// The id of a batch of the migration journal: the batch that made a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct BatchId(pub Id);

/// All links of an organization: (type, key) → object.
pub fn load(ctx: &ReadCtx<'_>, org: &Id) -> Result<HashMap<(String, String), Id>> {
    let mut stmt = ctx
        .own_tables()
        .prepare_cached("SELECT type, key, object_id FROM pri_migration_links WHERE org = ?1")?;
    let rows = stmt.query_map(params![org], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let (t, k, id) = row?;
        // The error names a link that cannot be read; it is never left out, or the next import
        // would enter its object a second time.
        if let Some(id) = engine::stored_id(Some(&id), "зв'язок з імпортованим об'єктом")?
        {
            out.insert((t, k), id);
        }
    }
    Ok(out)
}

/// Creates or moves a link.
pub fn save(
    ctx: &mut WriteCtx<'_>,
    org: Ref<Organization>,
    ty: &str,
    key: &str,
    id: &Id,
    batch: BatchId,
) -> Result<()> {
    let org = org.id();
    ctx.write_own(crate::schema::LINKS, Some(&org), ChangeFrom::Start, |own| {
        own.execute(
            "INSERT INTO pri_migration_links (org, type, key, object_id, batch_id) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (org, type, key) DO UPDATE SET object_id = excluded.object_id, batch_id = excluded.batch_id",
            params![org, ty, key, id, batch.0],
        )
    })?;
    Ok(())
}
