//! «Митні декларації не покривають більше, ніж надійшло», the core template `Covers` (Т6 without a
//! deadline): the posted customs declarations of a receipt together declare, by item, at most the
//! quantity that the receipt brought. A second declaration on the same goods would double the duty
//! and the tax credit of the VAT paid at customs; a partial clearance (600 + 400 of 1 000) is
//! lawful, since each declaration carries its own part.
//!
//! **Basis.** ПКУ п. 190.1 (the base of the VAT on import is the customs value of the imported
//! goods), п. 198.2, 201.12 (the tax credit on import is by the customs declaration that confirms
//! the payment of the tax): goods declared again are not a new import, and nothing is paid for them
//! a second time. The rule needs no norm of the customs code beyond that.
//!
//! Judged at write ([`engine::invariants::Gate::Commit`], error 1001): a declaration that claims
//! more than what is left of its receipt, and a receipt reduced or unposted under its declarations.

use engine::invariants::{BasisRef, Claim, Covers, Excess, Judged, Offer, Share};
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

use super::CustomsDeclaration;
use crate::documents::purchase_receipt::PurchaseReceipt;
use engine::typed::Kind;

/// The rule code.
pub const CODE: &str = "trade.customs_declarations_cover_receipt";

/// The goods of a document by item: the quantity of the rows (the receipt's and a declaration's
/// tables are both `goods` with `item` and `qty`).
const GOODS_BY_ITEM: Share = Share::Table {
    table: "goods",
    key: &["item"],
    value: "qty",
};

/// The rule (see the module documentation).
pub const CUSTOMS_COVER_RECEIPT: Covers = Covers::new(
    CODE,
    "Митні декларації надходження разом не охоплюють більше товару, ніж надійшло",
    "ПКУ п. 190.1, 198.2, 201.12 (податковий кредит при ввезенні — за митною декларацією, що підтверджує сплату податку)",
    Offer::document(&[PurchaseReceipt::CODE], GOODS_BY_ITEM),
    &[Claim::new(
        CustomsDeclaration::CODE,
        BasisRef::Column("receipt"),
        GOODS_BY_ITEM,
    )],
)
.message(message)
.cause("Товари одного надходження митниця оформлює один раз — повністю чи частинами; повторна декларація на ті самі товари задвоює мито в собівартості й податковий кредит з ПДВ, сплаченого на митниці (п. 190.1, 198.2, 201.12 ПКУ)")
.fix("Для часткового розмитнення вкажіть у декларації лише кількість, ще не оформлену («на підставі» надходження заповнює залишок); доплату мита й ПДВ за аркушем коригування митної декларації проводять документом «Додаткові витрати на придбання»")
.meta(meta);

/// The text of a finding: of a declaration (what is declared already and what it adds) or of the
/// receipt edited down under its declarations.
fn message(e: &Excess<'_>) -> String {
    // The rule's key is a single value, the item.
    let item = match e.key_names.first() {
        Some(name) => name.clone(),
        None => String::new(),
    };
    let (offered, claimed, own, excess) = (
        e.offered.decimal().normalize(),
        e.claimed.decimal().normalize(),
        e.own.decimal().normalize(),
        e.excess.decimal().normalize(),
    );
    match e.judged {
        Judged::Claim => {
            let before = (e.claimed - e.own).decimal().normalize();
            if e.claimed > e.own {
                format!(
                    "Товар «{item}» з «{}» уже оформлено митною декларацією: {before} з {offered}, а ця декларація додає ще {own} (більше на {excess})",
                    e.basis_title
                )
            } else {
                format!(
                    "Товар «{item}»: у «{}» надійшло лише {offered}, а декларація — на {own} (більше на {excess})",
                    e.basis_title
                )
            }
        }
        Judged::Basis => format!(
            "Товар «{item}»: митні декларації на підставі «{}» охоплюють {claimed}, а в надходженні — лише {offered} (більше на {excess}). Спершу скасуйте проведення декларацій або зменште в них кількість",
            e.basis_title
        ),
    }
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new(
        "Податковий кодекс України",
        "п. 190.1, 198.2, 201.12",
    ))
    .area("trade")
    .level(Level::L2)
    .gate(Gate::Commit)
    .outcome(Outcome::Business)
    .since("0.22.0")
    .cost(Cost::PerRecorder)
}
