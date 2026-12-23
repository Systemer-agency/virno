//! A statement on the module's own tables only reads (`query_row`, `query_map`, `exists`): it has
//! no `execute` to run a change prepared through `own_tables()`.
fn forget(r: &dyn engine::PostingReads) -> engine::Result<()> {
    r.own_tables()
        .prepare_cached("DELETE FROM pri_vat_erpn_statuses")?
        .execute([])
        .map(|_| ())
        .map_err(|e| engine::Error::internal(e.to_string()))
}

fn main() {
    let _ = forget;
}
