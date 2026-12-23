//! A column of the books is not REAL or BLOB:
//! `f32`, `f64` and bytes have no canonical form in the seal of the journal, so
//! `#[derive(BookColumns)]` refuses them.

#[derive(engine::typed::BookColumns)]
#[book(table = engine::platform::storage::tables::GL_ENTRIES, tag = "gl")]
struct WithReal {
    #[col(closing_input, money)]
    amount: f64,
}

#[derive(engine::typed::BookColumns)]
#[book(table = engine::platform::storage::tables::GL_ENTRIES, tag = "gl")]
struct WithBlob {
    #[col(protected, text)]
    content: Vec<u8>,
}

fn main() {}
