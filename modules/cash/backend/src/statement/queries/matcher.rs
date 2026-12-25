//! Recognition of statement lines: what document each line becomes and how sure we are.
//!
//! Rules, in order of priority:
//! 1. the other party is an own bank account → transfer / VAT account (СЕА) top-up;
//! 2. payments to the treasury (МФО 899998) or with a budget purpose → tax payment: the current
//!    format of наказ Мінфіну № 148 (`101;ПДФО за …` — the code of the kind of payment and free
//!    text) or the former `*;101;<код платника>;…;<ККДБ>;` of наказ № 666, still used by payers and
//!    banks; the tax is recognized by the budget classification code in the purpose, by the payee
//!    account of the tax in its card (`TaxRef::payee_ibans`), or by keywords — an account of the
//!    Treasury has no budget classification code in it, so the account alone names the tax only
//!    when a card holds it;
//! 3. bank commission keywords → bank fee;
//! 4. currency purchase, cash withdrawal / deposit keywords;
//! 5. salary and accountable payments (employee by РНОКПП or name);
//! 6. counterparty by ЄДРПОУ/РНОКПП, then by IBAN; customer payment or supplier payment (refunds
//!    for counterparties with contracts of the opposite kind only); the contract comes from the
//!    invoice whose number is mentioned in the purpose, otherwise from the only suitable contract;
//!    loans by keywords;
//! 7. an open customer invoice named in the purpose («рахунок № …»), when nothing in the line says
//!    that somebody else pays (counterparty taken from the invoice);
//! 8. otherwise — not recognized («на розгляд»); an invoice named by a payer who is not its
//!    customer is a hint of the reason only.
//!
//! Who pays is told by the details of the line — the code, the IBAN, the name ([`somebody_else`]) —
//! and never by a number in the free text: a number of a contract, an act or a waybill is not a
//! number of an invoice ([`invoice_mentions`]), and a number of an invoice does not overrule a
//! different code of the payer.

use std::collections::HashMap;
use std::sync::LazyLock;

use engine::cash::PaidDealView;
use engine::prelude::*;
use engine::typed::TypedRow;
use regex::Regex;

use crate::model::ops::{Direction, Op};
use crate::statement::parser::{Party, StatementDoc};
use engine::cash::{Holder, HolderKind};
use engine::core_catalogs::{CounterpartyData, TaxData};
use engine::kinds::{BankAccount, Counterparty, Tax};
use engine::settlements::contracts_of;
use engine::typed::Kind;
use kernel::{EdrpouOrRnokpp, Iban};

/// Bank code (МФО) of the State Treasury Service of Ukraine.
pub const TREASURY_BANK_CODE: &str = "899998";

/// Whether `account` is an account of the State Treasury Service: the МФО of a right IBAN (a
/// wrong one is not evidence, `Party::account`).
fn is_treasury(account: Option<&Iban>) -> bool {
    account
        .and_then(Iban::mfo)
        .is_some_and(|m| m.as_ref() == TREASURY_BANK_CODE)
}

/// The valid IBAN in the text of a card (`None` if blank or wrong).
fn iban_of(text: &str) -> Option<Iban> {
    // saturate: a text that is not an IBAN is none
    Iban::parse(text).ok()
}

/// A recognized line.
#[derive(Debug, Clone, PartialEq)]
pub struct LineMatch {
    /// `ownAccount`, `vatTopup`, `tax`, `bankFee`, `currencyPurchase`, `cash`, `salary`,
    /// `accountable`, `loan`, `counterparty`, `invoice`, `unknown`.
    pub kind: &'static str,
    pub doc_type: &'static str,
    pub operation: Option<Op>,
    /// 0–100.
    pub confidence: u8,
    pub reason: String,
    pub counterparty: Option<Id>,
    pub contract: Option<Id>,
    pub invoice: Option<Id>,
    pub tax: Option<Id>,
    pub employee: Option<Id>,
    /// Target account of an outgoing own transfer.
    pub target: Option<Id>,
    /// The document belongs to another own account (incoming leg of an own transfer: the
    /// payment is recorded on the source account).
    pub holder: Option<Id>,
    pub vat_rate: Option<&'static str>,
    /// The counterparty was created during the import.
    pub created_counterparty: bool,
}

impl LineMatch {
    fn new(
        kind: &'static str,
        doc_type: &'static str,
        op: Option<Op>,
        confidence: u8,
        reason: impl Into<String>,
    ) -> Self {
        LineMatch {
            kind,
            doc_type,
            operation: op,
            confidence,
            reason: reason.into(),
            counterparty: None,
            contract: None,
            invoice: None,
            tax: None,
            employee: None,
            target: None,
            holder: None,
            vat_rate: None,
            created_counterparty: false,
        }
    }
}

/// Human label of a confidence value.
pub fn confidence_label(c: u8) -> &'static str {
    match c {
        85..=100 => "висока",
        60..=84 => "середня",
        1..=59 => "низька",
        _ => "не розпізнано",
    }
}

#[derive(Debug, Clone)]
struct CounterpartyRef {
    id: Id,
    name: String,
    /// ЄДРПОУ / РНОКПП of the card (blank — not entered).
    code: String,
}

/// The ЄДРПОУ / РНОКПП a bank or a card names; `None`: blank, of another format or a filler
/// («0000000000», «9999999999» — how banks write a person without a code).
fn person_code(text: &str) -> Option<EdrpouOrRnokpp> {
    let text = text.trim();
    let mut digits = text.bytes();
    let first = digits.next()?;
    if digits.all(|d| d == first) {
        return None;
    }
    // saturate: a code of another format (a foreign tax number) is compared with none
    EdrpouOrRnokpp::parse(text).ok()
}

/// Whether two codes are of two persons: both are known and differ.
fn codes_differ(a: &str, b: &str) -> bool {
    matches!((person_code(a), person_code(b)), (Some(a), Some(b)) if a != b)
}

/// Whether the line says its party is not the counterparty of `card`: the codes tell, and when one
/// of them is not known — the names, which have nothing in common («Альфа» and «ФОП Іваненко»; a
/// name written shorter, «Петренко П. П.», does not contradict).
fn somebody_else(party: &Party, card: &CounterpartyRef) -> bool {
    if let (Some(a), Some(b)) = (person_code(&party.code), person_code(&card.code)) {
        return a != b;
    }
    matches!(
        (own_name(&party.name), own_name(&card.name)),
        (Some(a), Some(b)) if a != b
    )
}

/// The words of the legal forms a name is compared without: banks write them in full, short or
/// not at all.
const LEGAL_FORM_WORDS: &[&str] = &[
    "тов",
    "тдв",
    "фоп",
    "пп",
    "ат",
    "пат",
    "прат",
    "дп",
    "кп",
    "товариство",
    "з",
    "обмеженою",
    "додатковою",
    "відповідальністю",
    "публічне",
    "приватне",
    "акціонерне",
    "підприємство",
    "державне",
    "комунальне",
    "фізична",
    "особа",
    "підприємець",
];

/// The first word of the own name of a person (a name of a firm, a surname) in lower case, past the
/// quotes and the words of the legal form: «ТОВ «Ясен-Торг»» and «ТОВАРИСТВО З ОБМЕЖЕНОЮ
/// ВІДПОВІДАЛЬНІСТЮ "ЯСЕН-ТОРГ"» are «ясен».
fn own_name(name: &str) -> Option<String> {
    lower(name)
        .replace(['\'', '’', 'ʼ', '`'], "")
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty() && !LEGAL_FORM_WORDS.contains(w))
        .map(str::to_string)
}

/// The accounts a payment of a tax with the card account `card` goes to ([`TaxRef::payee_ibans`]).
fn payee_ibans(
    accounts: &[engine::accounting::cash::treasury::TreasuryAccount],
    card: Option<&str>,
) -> Vec<Iban> {
    let Some(own) = card.and_then(iban_of) else {
        return Vec::new();
    };
    let mut out: Vec<Iban> = engine::accounting::cash::treasury::same_code(accounts, own.as_str())
        .into_iter()
        .filter_map(|i| iban_of(&i))
        .collect();
    if !out.contains(&own) {
        out.push(own);
    }
    out
}

#[derive(Debug, Clone)]
struct TaxRef {
    id: Id,
    code: String,
    name: String,
    budget_code: String,
    /// The payee accounts of the tax: the one in the `tax` catalog (a valid IBAN only) and, for a
    /// Treasury account in м. Київ that changes by dates, every account of its code
    /// (`engine::accounting::cash::treasury::same_code`).
    payee_ibans: Vec<Iban>,
}

#[derive(Debug, Clone)]
struct EmployeeRef {
    id: Id,
    name: String,
    tax_id: String,
}

#[derive(Debug, Clone)]
pub(crate) struct InvoiceRef {
    pub id: Id,
    pub number: String,
    pub date: Date,
    pub counterparty: Option<Id>,
    pub contract: Option<Id>,
    /// The currency of the invoice, that of its contract (UAH without one); the total and the paid
    /// amount are in it.
    pub currency: String,
    pub total: Amount,
    /// Paid against the invoice, in its currency (В3 of 19.11.2026: the hryvnia equivalents of
    /// the receipts were compared with a total in dollars).
    pub paid: Amount,
}

/// Reference data loaded once per statement.
pub struct Lookup {
    pub org: Id,
    pub holder: Holder,
    own: Vec<Holder>,
    by_code: HashMap<String, CounterpartyRef>,
    by_iban: HashMap<Iban, CounterpartyRef>,
    /// Every card, by its id (the customer of an invoice).
    cards: HashMap<Id, CounterpartyRef>,
    taxes: Vec<TaxRef>,
    employees: Vec<EmployeeRef>,
    invoices: Vec<InvoiceRef>,
}

fn lower(s: &str) -> String {
    s.to_lowercase()
}

fn has_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(w))
}

#[expect(
    clippy::expect_used,
    reason = "a constant pattern: a mistake in it fails every test of the matcher"
)]
static MENTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    // The number of a document: up to four letters of the prefix and the digits.
    const NUMBER: &str = r"[a-zа-яіїєґ]{0,4}-?\d{1,20}";
    // A word of an invoice («рахунок-договір» is an invoice too), with or without the number right
    // after it.
    let invoice = format!(
        r"\b(?P<invoice>рахун\p{{L}}*(?:\s?-\s?(?:догов|факт)\p{{L}}*)?|рах(?:-ф\p{{L}}*)?\b\.?|сч(?:[её]т\p{{L}}*|\.)|інвойс\p{{L}}*|invoice)(?:\s*(?:№|#|n\b|no\b\.?)?\s*(?P<direct>{NUMBER}))?"
    );
    // A word of another document the next number is of.
    let other = r"\b(?P<other>дог(?:ов\p{L}*|-р\p{L}*)?\b\.?|д[-/]р\p{L}*|контракт\p{L}*|contract|угод\p{L}*|agreement|накладн\p{L}*|видатков\p{L}*|[трвпі]н\b|ттн\b|акт(?:у|ом|а|и|ів|ах|ами)?\b|специфікац\p{L}*|спецификац\p{L}*|замовл\p{L}*|заказ\p{L}*|заявк\p{L}*|order|додат(?:ок|к)\p{L}*|приложен\p{L}*|доручен\p{L}*|інструкц\p{L}*|квитанц\p{L}*|чек\p{L}*|поліс\p{L}*|довірен\p{L}*|рішенн\p{L}*|наказ\p{L}*|справ\p{L}*|тендер\p{L}*|лот\p{L}*)";
    let bare = format!(r"(?:№|#)\s*(?P<bare>{NUMBER})");
    Regex::new(&format!("(?i){invoice}|{other}|{bare}")).expect("valid regex")
});

/// A purpose of a budget payment under наказ Мінфіну № 148 (розд. II п. 2): the code of the kind of
/// payment (three digits, додаток 1) and the additional information, «101;…».
#[expect(
    clippy::expect_used,
    reason = "a constant pattern: a mistake in it fails every test of the matcher"
)]
static PAYMENT_KIND_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\d{3}\s*;").expect("valid regex"));

/// The format of a budget payment purpose, if it has one.
fn budget_purpose_format(purpose: &str) -> Option<&'static str> {
    if purpose.trim_start().starts_with("*;") {
        // The format of наказ Мінфіну № 666, which lost force on 01.07.2023, is still written by
        // payers and banks.
        Some("призначення у форматі «*;код;…»")
    } else if PAYMENT_KIND_RE.is_match(purpose) {
        Some("призначення з кодом виду сплати «101;…»")
    } else {
        None
    }
}

#[expect(
    clippy::expect_used,
    reason = "a constant pattern: a mistake in it fails every test of the matcher"
)]
static VAT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)пдв\s*[(\-—]?\s*(20|14|7|0)\s*%").expect("valid regex"));

/// Normalized document number: `(letters, digits without leading zeros)`.
fn number_key(s: &str) -> Option<(String, String)> {
    let letters: String = s
        .chars()
        .take_while(|c| !c.is_ascii_digit())
        .filter(|c| c.is_alphabetic())
        .collect::<String>()
        .to_uppercase();
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    let digits = digits.trim_start_matches('0').to_string();
    if digits.is_empty() {
        None
    } else {
        Some((letters, digits))
    }
}

/// A number in the text of a purpose that may be the number of an invoice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceMention {
    letters: String,
    digits: String,
    /// The text calls it an invoice («рахунок № 45»); `false`: a number without a word of any
    /// document («Оплата № 45»).
    named: bool,
}

/// The numbers of invoices a purpose names. The number belongs to the nearest word of a document
/// before it: the number of a contract, an act, a waybill («договір № 7») is not a number of an
/// invoice.
pub fn invoice_mentions(purpose: &str) -> Vec<InvoiceMention> {
    /// The document the text spoke of last.
    #[derive(Clone, Copy, PartialEq)]
    enum Of {
        Nothing,
        Invoice,
        Other,
    }
    let mut of = Of::Nothing;
    let mut out = Vec::new();
    for c in MENTION_RE.captures_iter(purpose) {
        if c.name("invoice").is_some() {
            of = Of::Invoice;
        } else if c.name("other").is_some() {
            of = Of::Other;
        }
        if of == Of::Other {
            continue;
        }
        if let Some((letters, digits)) = c
            .name("direct")
            .or_else(|| c.name("bare"))
            .and_then(|m| number_key(m.as_str()))
        {
            out.push(InvoiceMention {
                letters,
                digits,
                named: of == Of::Invoice,
            });
        }
    }
    out
}

/// VAT rate code mentioned in a purpose: `exempt` for «без ПДВ», the rate for «ПДВ 20%».
pub fn purpose_vat_rate(purpose: &str) -> Option<&'static str> {
    let l = lower(purpose);
    if has_any(
        &l,
        &[
            "без пдв",
            "без податку на додану вартість",
            "пдв не обкладається",
        ],
    ) {
        return Some("EXEMPT");
    }
    VAT_RE
        .captures(&l)
        .and_then(|c| match c.get(1).map(|m| m.as_str()) {
            Some("20") => Some("20"),
            Some("14") => Some("14"),
            Some("7") => Some("7"),
            Some("0") => Some("0"),
            _ => None,
        })
}

const TAX_KEYWORDS: &[(&str, &[&str])] = &[
    (
        "vat",
        &[
            "пдв",
            "податок на додану вартість",
            "податку на додану вартість",
        ],
    ),
    (
        "pdfo",
        &[
            "пдфо",
            "податок на доходи фізичних осіб",
            "податку на доходи фізичних осіб",
        ],
    ),
    (
        "military_levy",
        &[
            "військовий збір",
            "військового збору",
            "військ.збір",
            "військ. збір",
        ],
    ),
    (
        "esv",
        &[
            "єсв",
            "єдиний соціальний внесок",
            "єдиного соціального внеску",
            // «Єдиний внесок за липень» — the name of the payment in the Закон № 2464-VI
            // («єдиний внесок на загальнообов'язкове державне соціальне страхування»)
            "єдиний внесок",
            "єдиного внеску",
        ],
    ),
    (
        "profit_tax",
        &["податок на прибуток", "податку на прибуток"],
    ),
];

const FEE_WORDS: &[&str] = &[
    "комісія",
    "комісії",
    "комiсiя",
    "розрахунково-касове",
    "розрахунково касове",
    "рко ",
    "за обслуговування рахунку",
    "плата за обслуговування",
    "абонентська плата",
    "банківські послуги",
];

impl Lookup {
    pub fn load(ctx: &ReadCtx<'_>, org: Id, holder: Holder) -> Result<Lookup> {
        let mut own = Vec::new();
        for item in ctx.catalog_items(BankAccount::CODE, Some(&org))? {
            if !item.deletion_mark {
                own.push(Holder::from_item(ctx, HolderKind::Bank, &item)?);
            }
        }
        let mut by_code = HashMap::new();
        let mut by_iban = HashMap::new();
        let mut cards = HashMap::new();
        for c in ctx.catalog_items(Counterparty::CODE, None)? {
            if c.deletion_mark || c.is_group {
                continue;
            }
            let card = c.data_draft::<CounterpartyData>().strict()?;
            let r = CounterpartyRef {
                id: c.id,
                name: c.name.clone(),
                // saturate: a card without a code matches by none
                code: card.edrpou.unwrap_or_default().trim().to_string(),
            };
            cards.insert(r.id, r.clone());
            if !r.code.is_empty() {
                by_code.entry(r.code.clone()).or_insert_with(|| r.clone());
            }
            if let Some(iban) = card.iban.as_deref().and_then(iban_of) {
                by_iban.entry(iban).or_insert(r);
            }
        }
        // The Treasury accounts of the database (the set `engine.treasury_kyiv` of the pack).
        let accounts = engine::accounting::cash::treasury::accounts(ctx)?;
        let taxes = ctx
            .catalog_items(Tax::CODE, None)?
            .into_iter()
            .filter(|t| !t.deletion_mark)
            .map(|t| {
                let card = t.data_draft::<TaxData>().strict()?;
                Ok(TaxRef {
                    id: t.id,
                    code: t.code.clone(),
                    name: t.name.clone(),
                    // saturate: a card without a budget code matches by none
                    budget_code: card.budget_code.unwrap_or_default(),
                    payee_ibans: payee_ibans(&accounts, card.payee_iban.as_deref()),
                })
            })
            .collect::<Result<_>>()?;
        let mut employees = Vec::new();
        for e in engine::people::employees(ctx, None)? {
            if e.deletion_mark || e.is_group {
                continue;
            }
            if e.org.is_some_and(|o| o != org) {
                continue;
            }
            let mut tax_id = String::new();
            // The tax number of the card under its key and under the keys that older databases use.
            let label = <engine::people::EmployeeData as engine::typed::FieldSet>::F
                .rnokpp
                .label();
            for k in ["rnokpp", "ipn", "taxId", "inn"] {
                tax_id = e.data.text_of(k, label)?;
                if !tax_id.is_empty() {
                    break;
                }
            }
            employees.push(EmployeeRef {
                id: e.id,
                name: e.name.clone(),
                tax_id,
            });
        }
        let invoices = load_invoices(ctx, &org)?;
        Ok(Lookup {
            org,
            holder,
            own,
            by_code,
            by_iban,
            cards,
            taxes,
            employees,
            invoices,
        })
    }

    /// Own bank account by IBAN (other than the statement account).
    fn own_account(&self, iban: Option<&Iban>) -> Option<&Holder> {
        let iban = iban?;
        self.own
            .iter()
            .find(|h| h.id != self.holder.id && iban_of(&h.iban).as_ref() == Some(iban))
    }

    fn counterparty(&self, party: &Party) -> Option<(&CounterpartyRef, &'static str)> {
        if !party.code.is_empty()
            && let Some(c) = self.by_code.get(&party.code)
        {
            return Some((c, "за кодом ЄДРПОУ/РНОКПП"));
        }
        // An account in the card of a person with another code (a transit account of a bank, a
        // mistake of the card) does not make the party that person.
        self.holder_of_account(party)
            .filter(|c| !codes_differ(&party.code, &c.code))
            .map(|c| (c, "за IBAN"))
    }

    /// The counterparty whose card has the account of the party. A wrong IBAN is not evidence:
    /// the line is matched by the code of the party only.
    fn holder_of_account(&self, party: &Party) -> Option<&CounterpartyRef> {
        self.by_iban.get(party.account()?.iban())
    }

    /// Registers a counterparty created during the import, so later lines find it.
    pub fn remember_counterparty(&mut self, id: Id, name: &str, party: &Party) {
        let r = CounterpartyRef {
            id,
            name: name.to_string(),
            code: party.code.trim().to_string(),
        };
        self.cards.insert(id, r.clone());
        if !party.code.is_empty() {
            self.by_code.insert(party.code.clone(), r.clone());
        }
        if let Some(account) = party.account() {
            self.by_iban.insert(account.iban().clone(), r);
        }
    }

    fn employee(&self, party: &Party) -> Option<&EmployeeRef> {
        if !party.code.is_empty()
            && let Some(e) = self.employees.iter().find(|e| e.tax_id == party.code)
        {
            return Some(e);
        }
        let name = lower(party.name.trim());
        if name.is_empty() {
            return None;
        }
        // A namesake: the РНОКПП of the line is of another person (the ЄДРПОУ of a bank that passes
        // the money to the card says nothing of the employee).
        let namesake = |e: &EmployeeRef| {
            matches!(person_code(&party.code), Some(EdrpouOrRnokpp::Rnokpp(_)))
                && codes_differ(&party.code, &e.tax_id)
        };
        self.employees.iter().find(|e| {
            let n = lower(e.name.trim());
            !n.is_empty() && (n == name || name.contains(&n)) && !namesake(e)
        })
    }

    /// The latest open invoice the purpose names: of the known payer `counterparty`, or —
    /// `None` — of any customer, and then only a number the text calls an invoice.
    fn open_invoice(
        &self,
        purpose: &str,
        counterparty: Option<Id>,
        on: Date,
    ) -> Option<&InvoiceRef> {
        let mut mentions = invoice_mentions(purpose);
        if counterparty.is_none() {
            mentions.retain(|m| m.named);
        }
        if mentions.is_empty() {
            return None;
        }
        self.invoices
            .iter()
            .filter(|inv| inv.date <= on && inv.paid < inv.total)
            // A line of a USD account pays an invoice in USD (the contract of a payment is in the
            // account currency, `money_common::validate::check_contract`).
            .filter(|inv| inv.currency == self.holder.currency)
            .filter(|inv| counterparty.is_none() || inv.counterparty == counterparty)
            .filter(|inv| {
                let Some((letters, digits)) = number_key(&inv.number) else {
                    return false;
                };
                mentions
                    .iter()
                    .any(|m| m.digits == digits && (m.letters.is_empty() || m.letters == letters))
            })
            .max_by_key(|inv| inv.date)
    }

    /// Recognizes a line in the given direction.
    pub fn recognize(
        &self,
        ctx: &ReadCtx<'_>,
        doc: &StatementDoc,
        dir: Direction,
    ) -> Result<LineMatch> {
        let other = match dir {
            Direction::In => &doc.payer,
            Direction::Out => &doc.payee,
        };
        let purpose = lower(&doc.purpose);
        let account = other.account();
        let iban = account.as_ref().map(|a| a.iban());
        let receipt = "cash.bank_receipt";
        let payment = "cash.bank_payment";
        // 1. Own accounts.
        if let Some(own) = self.own_account(iban) {
            let to_sea = match dir {
                Direction::Out => own.is_vat_account() && !self.holder.is_vat_account(),
                Direction::In => self.holder.is_vat_account() && !own.is_vat_account(),
            };
            let op = if to_sea {
                Op::VatAccountTopup
            } else {
                Op::OwnTransfer
            };
            let mut m = LineMatch::new(
                if to_sea { "vatTopup" } else { "ownAccount" },
                payment,
                Some(op),
                95,
                format!("Рахунок контрагента — власний рахунок «{}»", own.name),
            );
            match dir {
                Direction::Out => m.target = Some(own.id),
                Direction::In => {
                    m.holder = Some(own.id);
                    m.target = Some(self.holder.id);
                    m.confidence = 90;
                    m.reason = format!(
                        "Надходження з власного рахунку «{}»: переказ відображається списанням з того рахунку",
                        own.name
                    );
                }
            }
            return Ok(m);
        }
        // 2. Taxes.
        let treasury = is_treasury(iban);
        let tax_format = budget_purpose_format(&doc.purpose);
        if dir == Direction::Out && (treasury || tax_format.is_some()) {
            // saturate: the reason shown when the line names no tax format
            let why = tax_format.unwrap_or("отримувач — Казначейство (МФО 899998)");
            if let Some(t) = self
                .taxes
                .iter()
                .find(|t| !t.budget_code.is_empty() && doc.purpose.contains(&t.budget_code))
            {
                let mut m = LineMatch::new(
                    "tax",
                    payment,
                    Some(Op::TaxPayment),
                    95,
                    format!(
                        "Сплата податку «{}»: {why}, код бюджетної класифікації {}",
                        t.name, t.budget_code
                    ),
                );
                m.tax = Some(t.id);
                return Ok(m);
            }
            // A purpose in the format of наказ № 148 has no budget classification code, so the
            // account of the payee names the tax when it is the payee account of the tax in the
            // catalog (for a city account that changes by dates, any account of its code). The
            // digits of a Treasury account are not a budget classification code (UA71 899998 0313
            // 0900 6300 0026 001 is the military levy of Kyiv), so an account that no card holds
            // does not name a tax.
            if let Some(payee) = iban
                && let Some(t) = self.taxes.iter().find(|t| t.payee_ibans.contains(payee))
            {
                let mut m = LineMatch::new(
                    "tax",
                    payment,
                    Some(Op::TaxPayment),
                    95,
                    format!(
                        "Сплата податку «{}»: {why}, рахунок отримувача — рахунок цього податку",
                        t.name
                    ),
                );
                m.tax = Some(t.id);
                return Ok(m);
            }
            for (code, words) in TAX_KEYWORDS {
                if has_any(&purpose, words)
                    && let Some(t) = self.taxes.iter().find(|t| t.code == *code)
                {
                    let mut m = LineMatch::new(
                        "tax",
                        payment,
                        Some(Op::TaxPayment),
                        85,
                        format!(
                            "Сплата податку «{}»: {why}, назва податку в призначенні",
                            t.name
                        ),
                    );
                    m.tax = Some(t.id);
                    return Ok(m);
                }
            }
            return Ok(LineMatch::new(
                "tax",
                payment,
                Some(Op::TaxPayment),
                50,
                format!("Схоже на сплату податку ({why}), але податок не визначено"),
            ));
        }
        // 3. Bank fees.
        if dir == Direction::Out && has_any(&purpose, FEE_WORDS) {
            return Ok(LineMatch::new(
                "bankFee",
                payment,
                Some(Op::BankFee),
                90,
                "Банківська комісія: ключові слова в призначенні",
            ));
        }
        // 4. Currency purchase, cash.
        if dir == Direction::Out && purpose.contains("купівл") && purpose.contains("валют")
        {
            return Ok(LineMatch::new(
                "currencyPurchase",
                "cash.currency_purchase",
                None,
                80,
                "Купівля іноземної валюти: ключові слова в призначенні",
            ));
        }
        if dir == Direction::Out
            && has_any(
                &purpose,
                &["зняття готівки", "видача готівки", "отримання готівки"],
            )
        {
            return Ok(LineMatch::new(
                "cash",
                payment,
                Some(Op::CashWithdrawal),
                80,
                "Зняття готівки: ключові слова в призначенні",
            ));
        }
        if dir == Direction::In
            && has_any(
                &purpose,
                &[
                    "внесення готівки",
                    "здача готівки",
                    "інкасац",
                    "торгова виручка",
                    "торгової виручки",
                ],
            )
        {
            return Ok(LineMatch::new(
                "cash",
                receipt,
                Some(Op::CashDeposit),
                80,
                "Внесення готівки: ключові слова в призначенні",
            ));
        }
        // 5. Salary and accountable persons.
        if dir == Direction::Out {
            let salary = has_any(&purpose, &["заробітн", "зарплат", "з/п", "з/плат"]);
            let accountable = has_any(&purpose, &["під звіт", "підзвіт"]);
            if salary || accountable {
                let (kind, op, text) = if salary {
                    ("salary", Op::SalaryPayment, "Виплата заробітної плати")
                } else {
                    ("accountable", Op::AccountableIssue, "Видача під звіт")
                };
                let mut m = LineMatch::new(
                    kind,
                    payment,
                    Some(op),
                    60,
                    format!("{text}: ключові слова в призначенні; працівника не визначено"),
                );
                if let Some(e) = self.employee(other) {
                    m.employee = Some(e.id);
                    m.confidence = 85;
                    m.reason = format!("{text}: працівник «{}»", e.name);
                }
                return Ok(m);
            }
        }
        // 6. Counterparties.
        let vat_rate = purpose_vat_rate(&doc.purpose);
        if let Some((cp, how)) = self.counterparty(other) {
            let party = KnownParty {
                id: cp.id,
                name: &cp.name,
                how,
            };
            let mut m = self.counterparty_match(ctx, doc, dir, party, &purpose)?;
            m.vat_rate = vat_rate;
            return Ok(m);
        }
        // 7. An invoice named in the purpose: the payer is its customer unless the line says it
        // is somebody else.
        let invoice = match dir {
            Direction::In => self.open_invoice(&doc.purpose, None, doc.date),
            Direction::Out => None,
        };
        let customer = invoice
            .and_then(|inv| inv.counterparty)
            .and_then(|id| self.cards.get(&id));
        if let (Some(inv), Some(cp)) = (invoice, customer)
            && !somebody_else(other, cp)
        {
            let mut m = LineMatch::new(
                "invoice",
                receipt,
                Some(Op::CustomerPayment),
                60,
                format!(
                    "Контрагента не знайдено за кодом і IBAN; визначено за рахунком № {} від {}",
                    inv.number,
                    kernel::format_date_ua(inv.date)
                ),
            );
            m.counterparty = Some(cp.id);
            m.contract = inv.contract;
            m.invoice = Some(inv.id);
            m.vat_rate = vat_rate;
            return Ok(m);
        }
        // 8. Not recognized.
        let account_text = if other.wrong_iban() {
            format!("{}, що не є правильним IBAN", other.iban)
        } else {
            other.iban.clone()
        };
        let who = match (other.code.is_empty(), other.iban.is_empty()) {
            (false, false) => format!("з кодом {} і рахунком {account_text}", other.code),
            (false, true) => format!("з кодом {}", other.code),
            (true, false) => format!("з рахунком {account_text}"),
            (true, true) => "без коду і рахунку".to_string(),
        };
        let (doc_type, op) = match dir {
            Direction::In => (receipt, Op::OtherIncome),
            Direction::Out => (payment, Op::OtherExpense),
        };
        let mut m = LineMatch::new(
            "unknown",
            doc_type,
            Some(op),
            0,
            format!(
                "Не розпізнано: контрагента «{}» {who} немає в довіднику — рядок потребує розгляду",
                other.name
            ),
        );
        if let Some(cp) = self.holder_of_account(other) {
            m.reason.push_str(&format!(
                "; рахунок записано в картці «{}» з іншим кодом {} — перевірте картку",
                cp.name, cp.code
            ));
        }
        if let (Some(inv), Some(cp)) = (invoice, customer) {
            m.reason.push_str(&format!(
                "; у призначенні — рахунок № {} від {} покупця «{}»: якщо платять за нього, оберіть його вручну",
                inv.number,
                kernel::format_date_ua(inv.date),
                cp.name
            ));
        }
        m.vat_rate = vat_rate;
        Ok(m)
    }

    /// Match for a known counterparty: payment or refund, loan, contract and invoice.
    pub fn counterparty_match(
        &self,
        ctx: &ReadCtx<'_>,
        doc: &StatementDoc,
        dir: Direction,
        party: KnownParty<'_>,
        purpose: &str,
    ) -> Result<LineMatch> {
        let KnownParty {
            id: cp,
            name: cp_name,
            how,
        } = party;
        let contracts = contracts_of(ctx, &self.org, engine::typed::Ref::new(cp))?;
        let has_sale = contracts.iter().any(|(_, k, _)| k == "SALE");
        let has_purchase = contracts.iter().any(|(_, k, _)| k == "PURCHASE");
        let doc_type = match dir {
            Direction::In => "cash.bank_receipt",
            Direction::Out => "cash.bank_payment",
        };
        let loan = match dir {
            Direction::In => {
                has_any(purpose, &["кредит", "позик"])
                    && !has_any(purpose, &["повернення", "погашення"])
            }
            Direction::Out => has_any(
                purpose,
                &[
                    "погашення кредиту",
                    "повернення кредиту",
                    "погашення позики",
                    "повернення позики",
                    "погашення тіла кредиту",
                ],
            ),
        };
        if loan {
            let op = if dir == Direction::In {
                Op::Loan
            } else {
                Op::LoanRepayment
            };
            let mut m = LineMatch::new(
                "loan",
                doc_type,
                Some(op),
                80,
                format!(
                    "{}: контрагент «{cp_name}» ({how}), ключові слова в призначенні",
                    op.label()
                ),
            );
            m.counterparty = Some(cp);
            let other: Vec<Id> = contracts
                .iter()
                .filter(|(_, k, _)| k == "OTHER")
                .map(|(id, _, _)| *id)
                .collect();
            if let [only] = other.as_slice() {
                m.contract = Some(*only);
            }
            return Ok(m);
        }
        let (op, expected, mut confidence): (Op, &str, u8) = match dir {
            Direction::In if has_purchase && !has_sale => (Op::SupplierRefund, "PURCHASE", 70),
            Direction::In => (Op::CustomerPayment, "SALE", 95),
            Direction::Out if has_sale && !has_purchase => (Op::CustomerRefund, "SALE", 70),
            Direction::Out => (Op::SupplierPayment, "PURCHASE", 95),
        };
        if op.is_refund() && purpose.contains("поверн") {
            confidence = 85;
        }
        if how == "за IBAN" {
            confidence = confidence.saturating_sub(5);
        }
        let mut m = LineMatch::new(
            "counterparty",
            doc_type,
            Some(op),
            confidence,
            format!("{}: контрагент «{cp_name}» знайдено {how}", op.label()),
        );
        m.counterparty = Some(cp);
        if op == Op::CustomerPayment
            && let Some(inv) = self.open_invoice(&doc.purpose, Some(cp), doc.date)
        {
            m.invoice = Some(inv.id);
            m.contract = inv.contract;
            m.reason.push_str(&format!(
                "; оплата рахунку № {} від {}",
                inv.number,
                kernel::format_date_ua(inv.date)
            ));
            m.confidence = m.confidence.max(95);
        }
        if m.contract.is_none() {
            let suitable: Vec<Id> = contracts
                .iter()
                .filter(|(_, k, cur)| k == expected && *cur == self.holder.currency)
                .map(|(id, _, _)| *id)
                .collect();
            match suitable.as_slice() {
                [only] => m.contract = Some(*only),
                [] => {
                    m.confidence = m.confidence.saturating_sub(20);
                    m.reason
                        .push_str("; договір не знайдено — вкажіть його перед проведенням");
                }
                _ => {
                    m.confidence = m.confidence.saturating_sub(20);
                    m.reason
                        .push_str("; знайдено кілька договорів — оберіть потрібний");
                }
            }
        }
        Ok(m)
    }
}

/// Customer invoices of the organization with the amounts already paid against them, in the
/// currency of each invoice (П(С)БО 21 п. 4, 5: an operation in a foreign currency is kept in it).
/// A receipt pays in the currency of its account or cash desk, which is the currency of its
/// contract (`money_common::validate::check_contract`); a receipt in a currency other than the
/// invoice's does not pay it.
fn load_invoices(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<InvoiceRef>> {
    use crate::queries::invoice_payments::{invoices, paid_of};
    let docs = invoices(ctx, org)?;
    // What the receipts paid, by the single convention of the program: the same one that the port
    // `engine::ports::InvoicePayments` gives the trade module.
    let paid = paid_of(ctx, org, docs.iter().map(|(_, k)| k), None)?;
    docs.into_iter()
        .map(|(d, k)| {
            Ok(InvoiceRef {
                id: d.id,
                number: d.number.clone(),
                date: d.date,
                counterparty: k.buyer,
                // The contract of an invoice of any module: the key of the capability
                // (`engine::cash::PaidDealView`, plan §4б).
                contract: d.header.read(PaidDealView::F.contract)?.map(|r| r.id()),
                // A document without a total has nothing to pay (a blank total reads as zero).
                total: d.totals.get_amount("total")?,
                // saturate: a key without movements has a zero balance
                paid: paid.get(&d.id).copied().unwrap_or(Amount::ZERO),
                currency: k.currency,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tax_with_a_dated_kyiv_account_is_paid_to_any_account_of_its_code() {
        // The card keeps the account of 11011700 in use until 01.07.2026; a line of 20.11.2026 paid
        // to the account of 01.07–31.12.2026 is the same tax.
        let regular = "UA328999980313020198000026001";
        let temporary = "UA868999980313131029000026001";
        let account = |iban: &str, from: Option<&str>, to: Option<&str>| {
            engine::accounting::cash::treasury::TreasuryAccount::new(
                "11011700",
                "ГУК у м.Києві/м.Київ/11011700",
                "37993783",
                iban,
                from.map(|d| d.parse().unwrap()),
                to.map(|d| d.parse().unwrap()),
            )
        };
        let accounts = [
            account(regular, None, Some("2026-06-30")),
            account(temporary, Some("2026-07-01"), Some("2026-12-31")),
            account(regular, Some("2027-01-01"), None),
        ];
        let ibans = payee_ibans(&accounts, Some(regular));
        assert!(ibans.contains(&iban_of(temporary).unwrap()));
        assert!(ibans.contains(&iban_of(regular).unwrap()));
        // An account entered by the accountant is the only one.
        let own = "UA058999980314080699000026002";
        assert_eq!(
            payee_ibans(&accounts, Some(own)),
            vec![iban_of(own).unwrap()]
        );
        assert!(payee_ibans(&accounts, None).is_empty());
    }

    /// The mentions of a text as «letters digits», a number without the word of an invoice in
    /// brackets.
    fn mentions(text: &str) -> Vec<String> {
        invoice_mentions(text)
            .into_iter()
            .map(|m| {
                let n = format!("{}{}", m.letters, m.digits);
                if m.named { n } else { format!("({n})") }
            })
            .collect()
    }

    #[test]
    fn extracts_invoice_numbers() {
        for (text, expected) in [
            (
                "Оплата за товар згідно рах. №РП-000012 від 01.03.2026",
                vec!["РП12"],
            ),
            ("Оплата згідно рахунку 45, у т.ч. ПДВ", vec!["45"]),
            ("сплата по счету № 0077", vec!["77"]),
            ("Рахунок від 01.02.2026 № 7", vec!["7"]),
            ("Оплата рахунків № 5, № 6", vec!["5", "6"]),
            ("Рахунок-договір № 8 від 01.02.2026", vec!["8"]),
            ("Рахунок-фактура 9", vec!["9"]),
            ("Invoice No. 15", vec!["15"]),
            ("Оплата № 45 від 01.03.2026", vec!["(45)"]),
            ("Оплата за послуги", vec![]),
        ] {
            assert_eq!(mentions(text), expected, "{text}");
        }
    }

    /// A number belongs to the nearest word of a document before it.
    #[test]
    fn the_number_of_another_document_is_no_invoice() {
        for text in [
            "Аванс за товар, договір № 7",
            "Оплата зг. дог. № 7 від 01.02.2026",
            "Оплата за договором поставки товару від 01.02.2026 № 7",
            "Оплата, д-р № 7",
            "Оплата за контрактом №7",
            "Оплата за накладною № 7",
            "Оплата, акт № 7 від 28.02.2026",
            "Оплата за замовленням № 7",
            "Доплата, додаток № 7 до договору № 12",
        ] {
            assert!(mentions(text).is_empty(), "{text}: {:?}", mentions(text));
        }
        for (text, expected) in [
            ("Оплата рахунку № 12 за договором № 7", vec!["12"]),
            ("Договір № 7, рахунок № 12", vec!["12"]),
            ("Договір № 7, рах. 12", vec!["12"]),
        ] {
            assert_eq!(mentions(text), expected, "{text}");
        }
    }

    #[test]
    fn a_payer_is_compared_by_the_code_then_by_the_name() {
        let card = |name: &str, code: &str| CounterpartyRef {
            id: Id::new(),
            name: name.into(),
            code: code.into(),
        };
        let party = |name: &str, code: &str| Party {
            name: name.into(),
            code: code.into(),
            ..Party::default()
        };
        let known = card("ТОВ «Альфа»", "41000001");
        let blank = card("ТОВ «Ясен-Торг»", "");
        for (p, c, expected) in [
            (party("ТОВ «Інша назва»", "41000001"), &known, false),
            (party("ТОВ «Альфа»", "43000030"), &known, true),
            // A person without his own code: the name tells.
            (party("Альфа", "0000000000"), &known, false),
            (party("Іваненко Іван", "9999999999"), &known, true),
            (party("", ""), &known, false),
            (
                party(
                    "ТОВАРИСТВО З ОБМЕЖЕНОЮ ВІДПОВІДАЛЬНІСТЮ \"ЯСЕН-ТОРГ\"",
                    "43000030",
                ),
                &blank,
                false,
            ),
            (party("ТОВ «Клен»", "43000030"), &blank, true),
        ] {
            assert_eq!(somebody_else(&p, c), expected, "{p:?} — {c:?}");
        }
    }

    #[test]
    fn number_keys() {
        assert_eq!(number_key("РП-000012"), Some(("РП".into(), "12".into())));
        assert_eq!(number_key("12"), Some((String::new(), "12".into())));
        assert_eq!(number_key("РП-"), None);
    }

    #[test]
    fn vat_rate_from_purpose() {
        assert_eq!(
            purpose_vat_rate("Оплата, у т.ч. ПДВ 20% - 200.00"),
            Some("20")
        );
        assert_eq!(purpose_vat_rate("Оплата, ПДВ(7%)"), Some("7"));
        assert_eq!(purpose_vat_rate("Оплата послуг, без ПДВ"), Some("EXEMPT"));
        assert_eq!(purpose_vat_rate("Оплата"), None);
    }

    #[test]
    fn budget_purpose_formats() {
        // наказ Мінфіну № 148: the code of the kind of payment and free text
        assert!(budget_purpose_format("101;ПДФО за грудень 2025 р.").is_some());
        assert!(budget_purpose_format(" 140 ; податковий борг з податку на прибуток").is_some());
        // The former format of наказ № 666.
        assert!(
            budget_purpose_format("*;101;34554325;ПДФО за грудень 2025 р.;;11010100;").is_some()
        );
        // an ordinary purpose
        assert!(budget_purpose_format("Оплата за товари згідно з рахунком № 101").is_none());
        assert!(budget_purpose_format("1015;оплата").is_none());
    }

    #[test]
    fn confidence_labels() {
        assert_eq!(confidence_label(95), "висока");
        assert_eq!(confidence_label(70), "середня");
        assert_eq!(confidence_label(50), "низька");
        assert_eq!(confidence_label(0), "не розпізнано");
    }
}

/// A counterparty of the directory a statement line is matched to ([`Lookup::counterparty_match`]):
/// its id, its name and how it was found («за кодом ЄДРПОУ/РНОКПП», «за IBAN»…).
#[derive(Debug, Clone, Copy)]
pub struct KnownParty<'a> {
    pub id: Id,
    pub name: &'a str,
    pub how: &'a str,
}
