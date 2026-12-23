//! A module cannot open the closed set
//! of receipts by hand — the seal of the receipt is the engine's, and a composite receipt made by
//! `receipt!` checks every field: a text is not a receipt. The output of a `Command` —
//! `command_output_not_receipt`.
engine::receipt! {
    pub struct Named {
        pub id: engine::kernel::Id,
        pub name: String,
    }
}

fn main() {}
