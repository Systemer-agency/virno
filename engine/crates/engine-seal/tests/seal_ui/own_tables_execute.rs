//! The reads that a posting may do give the module's own tables for reading only: a helper that
//! takes `&dyn PostingReads` (and is called from a use case, outside the `query_only` of the
//! posting) cannot write through `own_tables()`, because there is no connection.
fn forget(r: &dyn engine::PostingReads) -> engine::Result<()> {
    r.own_tables()
        .execute("DELETE FROM pri_vat_erpn_statuses", [])
        .map(|_| ())
        .map_err(|e| engine::Error::internal(e.to_string()))
}

fn main() {
    let _ = forget;
}
