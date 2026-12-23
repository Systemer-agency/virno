//! Structure and metadata of «Вибуття необоротних активів»: the kind (sale or liquidation,
//! [`DisposalKind`]; the buyer and the contract are fields of a sale only), the account the buyer
//! pays to, the account of the buyer's debt, the account and items of the residual value, the month
//! depreciation flag and the table of assets.

use engine::analytics::CostAddress;
use engine::assets::FixedAsset;
use engine::cash::receiving::receiving_account_field;
use engine::core_catalogs::{IncomeItem, SALE_CONTRACTS};
use engine::kinds::{BankAccount, Contract, Counterparty, ExpenseItem};
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, DocOperation, DocTables, DocTotals, FieldEnum, Kind, Ref};
use engine::vat::VatRate;
use kernel::Percent;

use super::{AssetDisposal, DISPOSAL, RESIDUAL_ACCOUNT_TEXT};
use crate::documents::common::{ContractCurrencyFields, VatLine, only_when};
use crate::documents::{ASSETS_LABEL, AssetCommissioning, AssetHeldForSale, AssetOpening};
use crate::model::choice::{AssetState, asset_choices};
use crate::registers::{HeldRecord, InUseRecord, SuspendedRecord, TaxRecord};

engine::typed_document!(
    AssetDisposal => header = DisposalHeader, tables = DisposalTables, totals = DisposalTotals
);

/// The kind of the disposal with the fields of a sale.
#[derive(DocOperation, Debug, Clone, PartialEq)]
pub enum DisposalOp {
    /// A sale (П(С)БО 27, Наказ 291). `validate` checks the contract with its own text («Для
    /// продажу вкажіть договір»), so the form does not require it.
    #[op(code = "SALE", label = "Продаж")]
    Sale {
        #[field(
            label = "Договір",
            ctor = crate::documents::common::asset_contract(
                DisposalHeader::F.counterparty.name(),
                SALE_CONTRACTS
            ),
            hint = "Заповнюється для продажу",
            meta = sale_choices
        )]
        contract: Option<Ref<Contract>>,
    },
    /// A liquidation (written off to 976).
    #[op(code = "LIQUIDATION", label = "Ліквідація")]
    Liquidation,
}

/// The choice of the contract applies to a sale only.
fn sale_choices(f: FieldMeta) -> FieldMeta {
    only_when(
        f,
        DisposalHeader::F.kind.name(),
        &[DisposalOpKind::Sale.code()],
    )
}

/// The account the buyer pays to, printed in the act of transfer (the core rule
/// `engine::cash::receiving`): a field of the core, shown for a sale.
fn receiving_account(_f: FieldMeta) -> FieldMeta {
    receiving_account_field(engine::cash::receiving::RECEIVING_ACCOUNT_RULE).visible_when(
        Condition::field_in(
            DisposalHeader::F.kind.name(),
            &[DisposalOpKind::Sale.code()],
        ),
    )
}

/// The account of the buyer's debt for a sale.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebtAccount {
    /// «361» means the settlements of the register; a nonresident buyer is posted to
    /// 362 «Розрахунки з іноземними покупцями» (Інструкція № 291, рах. 36).
    #[value(
        code = "361",
        label = "361 «Розрахунки з вітчизняними покупцями» (нерезидент — 362)"
    )]
    Customers,
    #[value(code = "377", label = "377 «Розрахунки з іншими дебіторами»")]
    OtherDebtors,
}

/// «Адреса витрат» of the residual value: the account (a sub-account of class 9 with expense items)
/// and the expense item.
fn residual_address(f: FieldMeta) -> FieldMeta {
    f.address_account(|a| {
        a.hint("Якщо не заповнено: 943 — для продажу, 976 — для ліквідації")
            .choice(ChoiceParam::values("$account", &["9"]).message(RESIDUAL_ACCOUNT_TEXT))
            .choice(
                ChoiceParam::value(engine::meta::LEAF_PARAM, json!(true))
                    .message(RESIDUAL_ACCOUNT_TEXT),
            )
            .choice(
                ChoiceParam::values("$subconto1", &[ExpenseItem::CODE])
                    .message(RESIDUAL_ACCOUNT_TEXT),
            )
    })
    .address_part::<ExpenseItem>(
        "Стаття витрат (залишкова вартість)",
        |p| {
            p.hint("Якщо не заповнено — «Списання необоротних активів»")
                .choice(
                    ChoiceParam::is_group(false)
                        .message("«{value}» — група статей витрат, оберіть статтю"),
                )
        },
    )
    .derived_part(
        super::RESIDUAL_ACCOUNT_RULE,
        "account",
        &[
            DisposalHeader::F.kind.name(),
            DisposalHeader::F.expense.name(),
        ],
    )
}

/// The ground on which a liquidation gives no VAT liabilities (ПКУ п. 189.9 абз. 2). Without one, a
/// liquidation that the payer decided on is a supply at the ordinary price, not below the carrying
/// amount (абз. 1).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VatExemption {
    /// None: the liquidation by the decision of the payer is a supply (п. 189.9 абз. 1).
    #[default]
    #[value(code = "NONE", label = "Немає — ліквідація за рішенням платника")]
    Liable,
    #[value(
        code = "FORCE_MAJEURE",
        label = "Знищення, зруйнування внаслідок непереборної сили"
    )]
    ForceMajeure,
    #[value(
        code = "WITHOUT_CONSENT",
        label = "Ліквідація без згоди платника, зокрема викрадення"
    )]
    WithoutConsent,
    #[value(
        code = "DISMANTLING_DOC",
        label = "Документ про знищення, розібрання або перетворення подано до ДПС"
    )]
    DismantlingDoc,
}

/// The header of «Вибуття необоротних активів».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DisposalHeader {
    #[field(
        label = "Вид вибуття",
        op,
        fields_after = counterparty,
        default_value(json!(DisposalOpKind::Liquidation.code()))
    )]
    pub kind: DisposalOp,
    /// The buyer: the deal party of a sale, filled from the contract. Its role is the buyer for any
    /// operation, and the field is shown for a sale only. `validate` checks it with its own text
    /// («Для продажу вкажіть покупця»).
    #[field(
        label = "Покупець",
        ctor = engine::core_catalogs::counterparty_ref(DisposalOp::F.contract.name()),
        hint = "Заповнюється для продажу",
        visible_when(Condition::field_in(Self::F.kind, &[DisposalOpKind::Sale.code()])),
        party(role = BUYER, settles)
    )]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(
        label = "Банківський рахунок організації",
        rename = "bankAccount",
        meta = receiving_account
    )]
    pub receiving_account: Option<Ref<BankAccount>>,
    /// The debt for a sold non-current asset is «інша дебіторська заборгованість»: 377, Balance
    /// line 1155 (Інструкція № 291 рах. 36, 377, 712; МР № 433 п. 2.27, 2.32). A blank value (a
    /// document saved before the field existed) also means 377.
    #[field(
        label = "Рахунок розрахунків з покупцем",
        default_value(json!(DebtAccount::OtherDebtors.code())),
        hint = "377 — борг за проданий необоротний актив (рядок 1155 Балансу); «Оплата від покупця» за договором закриває борг на 377. 361 — Інструкція № 291 відносить до рахунку 36 борг за продукцію, товари, роботи й послуги; у Балансі це рядок 1125 замість 1155"
    )]
    pub debt_account: Option<DebtAccount>,
    /// «Адреса витрат» of the residual value: the account (blank means by the kind,
    /// [`super::default_residual_account`]), the expense item (blank means «Списання необоротних
    /// активів») and the organization's types.
    #[field(label = "Рахунок списання залишкової вартості", meta = residual_address)]
    pub expense: Option<CostAddress>,
    #[field(
        label = "Стаття доходів (продаж)",
        hint = "Якщо не заповнено — «Дохід від реалізації необоротних активів» (рахунок 712)"
    )]
    pub income_item: Option<Ref<IncomeItem>>,
    /// Blank — yes.
    #[field(
        label = "Нарахувати амортизацію за місяць вибуття",
        default_value(json!(true)),
        hint = "Для об'єктів, утримуваних для продажу, амортизація вже не нараховується"
    )]
    pub accrue_depreciation: Option<bool>,
    #[field(label = "Підстава вибуття")]
    pub reason: Option<String>,
    /// ПКУ п. 189.9: blank means none (a liquidation that the payer decided on is a supply).
    #[field(
        label = "Підстава без податкових зобов'язань з ПДВ",
        default_value(json!(VatExemption::Liable.code())),
        hint = "Ліквідація ОЗ за рішенням платника ПДВ — постачання (п. 189.9 ПКУ); нестача (рахунок 947) без документа про викрадення і списання малоцінного необоротного активу — ПЗ за пп. «г» п. 198.5 ПКУ. Підстава знімає і ті, і ті",
        visible_when(Condition::field_in(Self::F.kind, &[DisposalOpKind::Liquidation.code()]))
    )]
    pub vat_exemption: Option<VatExemption>,
    #[field(
        label = "Документ до ДПС: дата",
        visible_when(Condition::field_in(Self::F.vat_exemption, &[VatExemption::DismantlingDoc.code()]))
    )]
    pub exemption_doc_date: Option<Date>,
    #[field(
        label = "Документ до ДПС: номер",
        visible_when(Condition::field_in(Self::F.vat_exemption, &[VatExemption::DismantlingDoc.code()]))
    )]
    pub exemption_doc_number: Option<String>,
    #[field(
        label = "Документ, що підтверджує знищення або ліквідацію без згоди",
        hint = "Сертифікат ТПП, акт про пожежу, витяг з ЄРДР",
        visible_when(
            Condition::field_in(Self::F.vat_exemption,
            &[VatExemption::ForceMajeure.code(), VatExemption::WithoutConsent.code()])
        )
    )]
    pub exemption_proof: Option<String>,
    /// The currency of a sale under a contract in a foreign currency and its NBU rate.
    #[field(flatten)]
    pub currency: ContractCurrencyFields,
}

/// A row: the asset disposed of, its balances before the document (computed) and the price of
/// a sale.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DisposalLine {
    #[field(
        key,
        label = "Необоротний актив",
        meta = |f| asset_choices(
            f,
            &[AssetState::InUse, AssetState::Held],
            "Необоротний актив «{value}» не перебуває в експлуатації і не утримується для продажу (не введений або вже вибув)",
        )
    )]
    pub asset: Ref<FixedAsset>,
    #[field(label = "Первісна вартість", read_only)]
    pub cost: Option<Amount>,
    /// The state before the document. The document itself accrues the depreciation of the month of
    /// disposal (П(С)БО 7 п. 29), and that depreciation is in its entries.
    #[field(
        label = "Знос",
        read_only,
        hint = "До проведення документа, без амортизації за місяць вибуття: її нараховує сам документ (дивіться проводки)"
    )]
    pub accumulated: Option<Amount>,
    #[field(
        label = "Залишкова вартість",
        read_only,
        hint = "До проведення документа, без амортизації за місяць вибуття; для об'єктів, утримуваних для продажу, — залишок на рахунку 286"
    )]
    pub residual: Option<Amount>,
    #[field(
        label = "Ціна продажу без ПДВ",
        hint = "Заповнюється для продажу; за договором у валюті — у валюті договору"
    )]
    pub amount: Option<Amount>,
    #[field(
        label = "Звичайна ціна без ПДВ (п. 189.9 ПКУ)",
        hint = "Ліквідація: порожньо — база ПДВ дорівнює балансовій вартості"
    )]
    pub liquidation_price: Option<Amount>,
    // The rate the sale forces, else the basic one (`common::LINE_RATE`).
    #[field(
        label = "Ставка ПДВ",
        derived(crate::documents::common::LINE_RATE, &["asset", "date"])
    )]
    pub vat_rate: Option<VatRate>,
    #[field(label = "ПДВ", read_only)]
    pub vat: Option<Amount>,
    #[field(label = "Сума з ПДВ", read_only)]
    pub total: Option<Amount>,
    /// Whether the asset was bought with VAT, and at which rate, for the compensating liabilities
    /// of a sale that is exempt from VAT or not an object of it (п. 198.5 ПКУ,
    /// [`super::compensating`]; not for an exempt sale under a contract whose benefit the law takes
    /// out of п. 198.5). There is no default: such a row of a VAT payer without this value is
    /// rejected. The program does not know how the asset came (an opening balance, an own
    /// construction) and does not tax by a guess.
    #[field(
        derived(super::INPUT_VAT_RULE, &["asset", "vatRate"]),
        label = "ПДВ при придбанні",
        hint = "Обов'язково для продажу зі ставкою «Звільнено» чи «Не є об'єктом оподаткування»: об'єкт, придбаний або виготовлений з ПДВ, дає податкові зобов'язання за пп. «б» / «а» п. 198.5 ПКУ — база — балансова (залишкова) вартість на початок місяця продажу (п. 189.1 ПКУ) за ставкою придбання, Дт 949 Кт 641, зведена ПН типу 09 / 08 останнім днем місяця. Придбаний до 01.07.2015 — «з ПДВ» лише тоді, коли ПДВ було включено до податкового кредиту; придбаний до реєстрації платником ПДВ — «Без ПЗ» (обирає програма), а поліпшений після реєстрації з податковим кредитом — «Частина вартості, придбана з податковим кредитом» з часткою поліпшення (обирає програма). Так само для нестачі (рахунок 947) і списання малоцінного необоротного активу: ПЗ за пп. «г» п. 198.5 ПКУ, Дт 947 / 976 Кт 641, зведена ПН типу 13"
    )]
    pub input_vat: Option<InputVat>,
    /// The share of the residual value bought with the tax credit, for [`InputVat::CreditShare`]:
    /// the history of the asset proposes it ([`super::credit_share`]), and the accountant corrects
    /// it.
    #[field(
        label = CREDIT_SHARE_LABEL,
        ctor = decimal,
        hint = CREDIT_SHARE_HINT,
        derived(super::INPUT_VAT_RULE, &["asset", "inputVat"])
    )]
    pub credit_share: Option<Percent>,
    /// Date and number of the purchase tax invoice, for графа 2 of the consolidated tax invoice of
    /// the п. 198.5 ПКУ liabilities ([`super::compensating::Acquisition`]).
    #[field(
        label = super::compensating::ACQUISITION_LABEL,
        hint = super::compensating::ACQUISITION_HINT
    )]
    pub acquisition_invoice: Option<String>,
}

/// Whether the VAT of an asset's purchase leads to compensating liabilities when the asset is sold
/// exempt from VAT or not as an object of it, and at which rate (п. 198.5 ПКУ: «за … необоротними
/// активами, придбаними або виготовленими з податком на додану вартість (для … придбаних або
/// виготовлених до 1 липня 2015 року, — у разі якщо … суми податку були включені до складу
/// податкового кредиту)»). The rate is that of the purchase (a provisional decision: the norm does
/// not name it; lines 4.1–4.3 of the return are split by rate; this is the program's reading).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputVat {
    #[value(code = "VAT_20", label = "З ПДВ 20 % — ПЗ за п. 198.5 ПКУ")]
    Vat20,
    #[value(code = "VAT_7", label = "З ПДВ 7 % — ПЗ за п. 198.5 ПКУ")]
    Vat7,
    #[value(code = "VAT_14", label = "З ПДВ 14 % — ПЗ за п. 198.5 ПКУ")]
    Vat14,
    /// Nothing to compensate: the asset was bought without VAT (from a non-payer, an exempt or a
    /// free receipt) or before the registration as a VAT payer, the liabilities were already
    /// charged (the asset began to be used in untaxed supplies earlier), or it was exported under
    /// the customs regime of export before.
    #[value(
        code = "NONE",
        label = "Без ПЗ за п. 198.5 ПКУ: придбано без ПДВ, ПЗ уже нараховано або об'єкт вивезено в режимі експорту"
    )]
    None,
    /// An asset bought before the registration as a VAT payer and improved after it with the tax
    /// credit: the liabilities are charged at 20 % on the share of the residual value that the
    /// improvement with the credit makes up («Частка з податковим кредитом, %»,
    /// [`super::credit_share`]). The rate of the improvement is not kept separately (a provisional
    /// decision, like the rate of the purchase above).
    #[value(
        code = "CREDIT_SHARE",
        label = "Частина вартості, придбана з податковим кредитом, — ПЗ за п. 198.5 ПКУ з частки 20 %"
    )]
    CreditShare,
}

impl InputVat {
    /// The rate of the compensating liabilities; `None` if there is nothing to compensate.
    pub const fn rate(self) -> Option<VatRate> {
        match self {
            InputVat::Vat20 => Some(VatRate::Twenty),
            InputVat::Vat7 => Some(VatRate::Seven),
            InputVat::Vat14 => Some(VatRate::Fourteen),
            InputVat::None => None,
            InputVat::CreditShare => Some(VatRate::Twenty),
        }
    }
}

/// The label of the row field «Частка з податковим кредитом, %» (the disposal and the untaxed use).
pub const CREDIT_SHARE_LABEL: &str = "Частка з податковим кредитом, %";

/// The hint of [`CREDIT_SHARE_LABEL`].
pub const CREDIT_SHARE_HINT: &str = "Для «ПДВ при придбанні: частина вартості, придбана з податковим кредитом»: частка залишкової вартості, що припадає на поліпшення з податковим кредитом. Програма рахує її з історії об'єкта, купленого до реєстрації платником ПДВ: (частка × залишкова вартість до поліпшення + поліпшення з податковим кредитом) / залишкова вартість на кінець місяця поліпшення. База ПЗ за п. 198.5 ПКУ — залишкова вартість на початок місяця × частка (п. 189.1 ПКУ). Частку можна виправити";

impl VatLine for DisposalLine {
    fn net(&self) -> Amount {
        // saturate: a blank row amount is zero, as the VAT recalculation took it
        self.amount.unwrap_or(Amount::ZERO)
    }
    fn rate(&self) -> Option<VatRate> {
        self.vat_rate
    }
    fn set_vat(&mut self, vat: Amount, total: Amount) {
        (self.vat, self.total) = (Some(vat), Some(total));
    }
}

impl VatLine for DisposalLineDraft {
    fn net(&self) -> Amount {
        // saturate: a blank amount of a draft row is zero, as the VAT recalculation took it
        self.amount.unwrap_or(Amount::ZERO)
    }
    fn rate(&self) -> Option<VatRate> {
        self.vat_rate
    }
    fn set_vat(&mut self, vat: Amount, total: Amount) {
        (self.vat, self.total) = (Some(vat), Some(total));
    }
}

/// The table parts of «Вибуття необоротних активів».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct DisposalTables {
    #[table(label = ASSETS_LABEL)]
    pub assets: Vec<DisposalLine>,
}

/// The totals (not shown under the form). For a sale: the price, the VAT, the total with VAT (in
/// the currency of the contract) and, under a contract in a foreign currency, the buyer's debt in
/// hryvnias that the posting books (`totalUah`). For a liquidation: the residual value as the
/// total. Both have the residual value.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct DisposalTotals {
    #[field(no_meta)]
    pub amount: Option<Amount>,
    #[field(no_meta)]
    pub vat: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
    #[field(no_meta)]
    pub total_uah: Option<Amount>,
    #[field(no_meta)]
    pub residual: Option<Amount>,
}

/// The metadata of the document type.
pub(super) fn meta() -> DocumentTypeMeta {
    let h = DisposalHeader::F;
    DocumentTypeMeta::of(
        DISPOSAL,
        "Вибуття необоротних активів",
        "Вибуття необоротних активів",)
.total_labels(&[
        engine::meta::total_labels::AMOUNT,
        engine::meta::total_labels::VAT,
        ("totalUah", "Усього, грн"),
        ("residual", "Залишкова вартість"),
    ])
.total_duplicate("total", "Усього", "residual").moves(&[
        engine::settlements::REGISTER,
        engine::vat::VAT_EVENTS,
        InUseRecord::CODE,
        HeldRecord::CODE,
        TaxRecord::CODE,
        SuspendedRecord::CODE,
    ])
    .number_prefix("ВНА-")
    .based_on_type::<AssetCommissioning>()
    .based_on_type::<AssetOpening>()
    .based_on_type::<AssetHeldForSale>()
    // An asset is disposed of after the base document brought it into its state (П(С)БО 7 п. 33).
    .base_date(BaseDate::consumes("вибуває об'єкт, що перебуває в обліку з дати цього документа"))
    // The base documents have no side (the buyer of a sale is entered in the disposal itself). The
    // base fills the assets, and the form ОЗ-3 names it as «Документ-підстава».
    .base_side_none("the bases have no side (the buyer of a sale is entered in the disposal itself): the base only fills the assets and is named as «Документ-підстава» of ОЗ-3")
    // The cards of the asset name no deal: a sale settles the balance of its contract.
    .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
    .header_of::<DisposalHeader>()
    // Semantic groups: the kind, the buyer and the contract of a sale have no group
    .facet(
        "Облік",
        &[
            h.debt_account.name(),
            h.expense.name(),
            h.income_item.name(),
            h.accrue_depreciation.name(),
        ],
    )
    .facet("Підстава", &[h.reason.name()])
    .tables_of::<DisposalTables>()
}
