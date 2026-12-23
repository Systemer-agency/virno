//! The compensating liabilities of a sale of a non-current asset that is exempt from VAT or not an
//! object of it (п. 198.5 ПКУ): «Платник податку зобов'язаний нарахувати податкові зобов'язання …
//! виходячи з бази оподаткування, визначеної відповідно до пункту 189.1 … за … необоротними
//! активами, придбаними або виготовленими з податком на додану вартість …, у разі якщо такі …
//! необоротні активи призначаються для їх використання або починають використовуватися: а) в
//! операціях, що не є об'єктом оподаткування … або місце постачання яких … розташоване за межами
//! митної території України; б) в операціях, звільнених від оподаткування …».
//!
//! A sale is such a use. A row at the rate «Не є об'єктом оподаткування» (an asset sold where it
//! lies outside the customs territory, пп. «а» п. 185.1, пп. «а» п. 186.1 ПКУ) gives пп. «а», and
//! the rate «Звільнено» (ст. 197, підрозд. 2 розд. XX ПКУ) gives пп. «б». This applies to an asset
//! bought with VAT (the row field `inputVat`, [`super::InputVat`]: required for such a row, because
//! the program does not guess how the asset came) of an organization that is a VAT payer on the
//! date. It does not apply to a row «Звільнено» under a contract whose VAT benefit code the law
//! takes out of п. 198.5 on the date of the sale (пп. «б» п. 198.5: п. 197.11; підрозд. 2 розд. XX:
//! п. 26, пп. 4 і 5 п. 32, п. 99, …: `engine::vat::benefits::compensation_excluded`, which reads
//! the same code as графа 9 of its tax invoice and table 2 of Д4).
//!
//! **Base** (п. 189.1 ПКУ): «база оподаткування за необоротними активами визначається виходячи з
//! балансової (залишкової) вартості, що склалася станом на початок звітного (податкового) періоду,
//! протягом якого здійснюються такі операції», that is, the carrying amount at the start of the
//! month of the sale, the same value as the minimum base of a taxable sale (п. 188.1;
//! [`super::min_base::vat_floor`]: for an asset that came on the balance during the month, its
//! carrying amount at the sale, as for the minimum base of п. 188.1); the price of the sale does
//! not matter. A fully depreciated asset gives nothing. The rate is that of the purchase
//! ([`super::InputVat::rate`]; the norm does not name it, so this is the program's reading).
//!
//! **Booking.** Dt 949 (the expense item «Податкові зобов'язання з ПДВ за п. 198.5, 199.1 ПКУ», as
//! for the compensating liabilities of a purchase, `mod-vat`) Ct 641, and per asset the event
//! `NOT_OBJECT_USE` / `EXEMPT_USE` of `vat_events` without a counterparty. «Сформувати ПН» of
//! `mod-vat` draws up the consolidated tax invoice of type 08 / 09, code 1, on the last day of the
//! month (Порядок № 1307, п. 8, 11); lines 4.1–4.3 of the VAT return.

use engine::acc;
use engine::accounting::registers::vat_events::VatEventRecord;
use engine::assets::FixedAsset;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{AnyDocRef, FieldId, Kind, Ref, TypedRow};
use engine::vat::conditional::{COMPENSATING_ITEM, Use};
use engine::vat::{self, VatEvent, VatRate, VatRates};
use kernel::{Percent, Rounding};

use super::{DISPOSAL, DisposalLine, InputVat};
use crate::documents::common::vat_on;
use crate::model::AssetCard;
use crate::rules::notices::AssetsNotice;

/// What графа 2 of the consolidated tax invoice for the liabilities of an asset names (Порядок
/// № 1307 п. 16 пп. 1 абз. 5: «у цій графі платником зазначаються дати складання та порядкові
/// номери податкових накладних, складених на такого платника податку при постачанні йому …
/// необоротних активів, за якими він визначає податкові зобов'язання відповідно до пункту 198.5»;
/// for the type 13 «також … опис»): the posted «Надходження необоротних активів» of the asset
/// (`mod-vat` finds the supplier's tax invoices registered на підставі them), and the date and
/// number the accountant typed in the row (an opening balance, an own construction, an invoice not
/// entered in the program), which go first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Acquisition {
    pub receipts: Vec<Id>,
    pub manual: Option<String>,
}

impl Acquisition {
    /// The acquisition of `asset`: its posted receipts and the row's `manual` text (none if blank).
    pub fn of(
        ctx: &dyn PostingReads,
        org: &Id,
        asset: Ref<FixedAsset>,
        manual: Option<&str>,
    ) -> Result<Self> {
        Ok(Acquisition {
            receipts: receipts_of(ctx, org, asset)?
                .into_iter()
                .map(|d| d.id)
                .collect(),
            manual: manual
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(str::to_string),
        })
    }

    /// Whether графа 2 has nothing to name: no receipt in the program and nothing typed.
    pub fn is_empty(&self) -> bool {
        self.receipts.is_empty() && self.manual.is_none()
    }
}

/// The label of the row field of [`Acquisition::manual`].
pub const ACQUISITION_LABEL: &str = "ПН придбання";

/// The hint of the row field of [`Acquisition::manual`].
pub const ACQUISITION_HINT: &str = "Дата складання й номер податкової накладної постачальника, за якою придбано об'єкт (наприклад, «12.01.2026 № 15»): їх зазначають у графі 2 зведеної податкової накладної за п. 198.5 ПКУ (п. 16 Порядку № 1307). Порожньо — програма бере вхідні ПН, зареєстровані на підставі «Надходження необоротних активів» об'єкта. Заповніть для об'єкта з вступних залишків, власного будівництва чи придбаного за ПН, якої немає в програмі";

/// The posted «Надходження необоротних активів» of `org` with a row of `asset`, by date.
pub(super) fn receipts_of(
    ctx: &dyn BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
) -> Result<Vec<Document>> {
    posted_naming(ctx, org, asset, crate::documents::asset_receipt::RECEIPT)
}

/// The posted documents of `doc_type` of `org` with a row of `asset`, in moment order: by the
/// index of the references (`ASSET_ROW`).
pub(super) fn posted_naming(
    ctx: &dyn BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    doc_type: &str,
) -> Result<Vec<Document>> {
    let mut docs: Vec<Document> = ctx
        .documents_naming(org, asset.into(), doc_type, crate::documents::ASSET_ROW)?
        .into_iter()
        .filter(|d| d.status == DocStatus::Posted)
        .collect();
    docs.sort_by_key(Document::moment);
    Ok(docs)
}

/// The warning of a row that charges liabilities on an asset with no receipt in the program and no
/// date and number of its purchase tax invoice typed in the row.
pub const ACQUISITION_MISSING: &str = "Об'єкт не має «Надходження необоротних активів» у програмі: у полі «ПН придбання» вкажіть дату складання й номер податкової накладної, за якою його придбано, — їх зазначають у графі 2 зведеної податкової накладної (п. 16 Порядку № 1307); без них там буде лише опис об'єкта";

/// An earlier start of use of an asset in supplies exempt from VAT or not an object of it, which
/// charged the compensating liabilities of п. 198.5 ПКУ (the events `EXEMPT_USE` / `NOT_OBJECT_USE`
/// of the asset, [`charged_before`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Charged {
    /// The document that charged them.
    pub doc: Id,
    /// The liabilities it charged.
    pub vat: Amount,
}

/// The liabilities of п. 198.5 ПКУ that another document dated not later than `date` has already
/// charged on `asset` (`own`, the document itself, is excluded). п. 198.5 compensates the tax
/// credit of the purchase once: for an asset that began to be used in untaxed supplies they were
/// charged then, so its later sale, exempt or outside the object, or its later start of use in
/// other untaxed supplies gives nothing more. The program does not see a return to taxable supplies
/// with the liabilities decreased by an adjustment (абз. 6 п. 198.5, «може зменшити», drawn up by
/// hand): the warning says so, and the accountant chooses the rate of the purchase. `None` if
/// nothing was charged.
pub fn charged_before(
    ctx: &dyn BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    date: Date,
    own: Option<AnyDocRef>,
) -> Result<Option<Charged>> {
    let e = VatEventRecord::F;
    // The documents that charge them are the disposals and the untaxed uses that name the asset
    // (found by the index of the references), up to the end of `date`, in moment order; their
    // events of the asset are read by the recorder.
    let through = MomentBound::end_of_day(date);
    let mut docs = posted_naming(ctx, org, asset, crate::documents::asset_disposal::DISPOSAL)?;
    docs.extend(posted_naming(
        ctx,
        org,
        asset,
        crate::documents::asset_untaxed_use::UNTAXED_USE,
    )?);
    docs.retain(|d| Some(AnyDocRef(d.id)) != own && through.includes(d.moment()));
    docs.sort_by_key(Document::moment);
    let asset = asset.id();
    let uses = [Use::Exempt.event().code(), Use::NotObject.event().code()];
    let mut by_doc: Vec<(Id, Amount)> = Vec::new();
    for d in docs {
        let mut vat = Amount::ZERO;
        for m in ctx.recorder_movements(&d.id)? {
            if m.register != vat::VAT_EVENTS
                || m.row.dim(e.direction.name()) != Some(vat::OUT)
                || !m
                    .row
                    .dim(e.event.name())
                    .is_some_and(|event| uses.contains(&event))
                || m.attrs_as::<engine::vat::attrs::VatEventAttrs>()?.asset != Some(asset)
            {
                continue;
            }
            let v = m.row.amount(e.vat_amount.name())?;
            vat += if m.sign < 0 { -v } else { v };
        }
        by_doc.push((d.id, vat));
    }
    Ok(by_doc
        .into_iter()
        .rfind(|(_, vat)| vat.is_positive())
        .map(|(doc, vat)| Charged { doc, vat }))
}

/// The warning of a row of an asset whose liabilities of п. 198.5 ПКУ were already charged by
/// `charged` (`by` is its title). With «Без ПЗ» they are not charged twice. With a rate chosen
/// (`again`) they are charged twice, which is right only after a return to taxable supplies with an
/// adjustment.
pub fn charged_text(by: &str, charged: &Charged, again: bool) -> String {
    let vat = crate::domain::text::fmt_uah(charged.vat);
    if again {
        return format!(
            "ПЗ за п. 198.5 ПКУ за цим об'єктом уже нараховано документом «{by}» ({vat}), а в рядку обрано ставку придбання — ПЗ нараховано вдруге. Так буває лише тоді, коли об'єкт повертали в оподатковувані операції і ці ПЗ зменшено розрахунком коригування (абз. 6 п. 198.5 ПКУ); інакше оберіть «Без ПЗ за п. 198.5 ПКУ»"
        );
    }
    format!(
        "ПЗ за п. 198.5 ПКУ за цим об'єктом уже нараховано документом «{by}» ({vat}): тоді його почали використовувати в неоподатковуваних операціях і податковий кредит компенсовано, тож удруге ПЗ не нараховуються — обрано «Без ПЗ за п. 198.5 ПКУ». Якщо після того об'єкт повертали в оподатковувані операції і ці ПЗ зменшено розрахунком коригування (абз. 6 п. 198.5 ПКУ), оберіть ставку придбання"
    )
}

/// The choice of «ПДВ при придбанні» of a row with its share «Частка з податковим кредитом, %»
/// (the share matters only for [`InputVat::CreditShare`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub input: InputVat,
    pub share: Option<Percent>,
}

impl Choice {
    /// The base of the row's liabilities, from the residual value at the start of the month `floor`
    /// (п. 189.1 ПКУ): the whole of it, or, for «частина вартості, придбана з податковим кредитом»,
    /// its share ([`super::credit_share`]). `None` if that share is blank.
    pub fn base(self, floor: Amount) -> Option<Amount> {
        match self.input {
            InputVat::Vat20 | InputVat::Vat7 | InputVat::Vat14 | InputVat::None => Some(floor),
            InputVat::CreditShare => self.share.map(|s| share_base(floor, s)),
        }
    }
}

/// The base of «частина вартості, придбана з податковим кредитом»: the residual value at the start
/// of the month `floor` × the share, to a kopeck. The row ([`Choice::base`]) and its warning
/// ([`registration_warning`]) both use this rule.
fn share_base(floor: Amount, share: Percent) -> Amount {
    floor.percent(share, Rounding::Kopeck)
}

/// What a blank «ПДВ при придбанні» of a row of `card` takes on `date` without the accountant's
/// choice (`own` is the document itself): «Без ПЗ» for an asset whose liabilities were already
/// charged ([`charged_before`]); «частина вартості, придбана з податковим кредитом» with its share
/// for an asset bought before the registration as a VAT payer and improved after it with the credit
/// ([`super::credit_share::improved_share`]); otherwise «Без ПЗ» for an asset bought before the
/// registration. `None` means the accountant chooses (the program does not know how the asset
/// came).
pub fn proposal(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
    date: Date,
    own: Option<AnyDocRef>,
) -> Result<Option<Choice>> {
    let asset = card.id;
    if charged_before(ctx, org, asset, date, own)?.is_some() {
        return Ok(Some(Choice {
            input: InputVat::None,
            share: None,
        }));
    }
    if let Some(share) = super::credit_share::improved_share(ctx, org, card, date)? {
        return Ok(Some(Choice {
            input: InputVat::CreditShare,
            share: Some(share),
        }));
    }
    Ok(
        bought_before_registration(ctx, org, asset)?.map(|_| Choice {
            input: InputVat::None,
            share: None,
        }),
    )
}

/// The choice a row posts with: the row's own (a blank share of [`InputVat::CreditShare`] takes the
/// share from the history of the asset, if any), or [`proposal`] if the row's choice is blank.
/// `None` means «ПДВ при придбанні» is required.
pub fn resolve(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
    date: Date,
    own: Option<AnyDocRef>,
    (input, share): (Option<InputVat>, Option<Percent>),
) -> Result<Option<Choice>> {
    match input {
        Some(InputVat::CreditShare) if share.is_none() => Ok(Some(Choice {
            input: InputVat::CreditShare,
            share: super::credit_share::improved_share(ctx, org, card, date)?,
        })),
        Some(input) => Ok(Some(Choice { input, share })),
        None => proposal(ctx, org, card, date, own),
    }
}

/// Derives «ПДВ при придбанні» and «Частка з податковим кредитом, %» of a row of an untaxed use of
/// `card` (`fields`, the disposal and the untaxed use): the choice is [`proposal`]; the share of
/// «частина вартості, придбана з податковим кредитом» comes from the history of the asset; any
/// other choice has no share. `field` is the derived field.
pub fn derive_choice<O>(
    ctx: &dyn BoundedReads,
    (org, card, date, own): (&Id, &AssetCard, Date, Option<AnyDocRef>),
    row: &Row,
    field: &str,
    (input, share): (FieldId<InputVat, O>, FieldId<Percent, O>),
) -> Result<Option<Value>> {
    if field == input.name() {
        let Some(p) = proposal(ctx, org, card, date, own)? else {
            return Ok(None);
        };
        return Ok(Some(engine::typed::FieldValue::write_value(&p.input)));
    }
    // saturate(input): a malformed choice of a draft is none; the check of the field reports it
    let value = match row.read(input).ok().flatten() {
        Some(InputVat::CreditShare) => super::credit_share::improved_share(ctx, org, card, date)?,
        Some(InputVat::Vat20 | InputVat::Vat7 | InputVat::Vat14 | InputVat::None) => {
            return Ok(Some(Value::Null));
        }
        None => proposal(ctx, org, card, date, own)?.and_then(|p| p.share),
    };
    let _ = share;
    // saturate: no choice: the field is empty
    Ok(Some(value.map_or(Value::Null, |v| {
        engine::typed::FieldValue::write_value(&v)
    })))
}

/// The error for a row with «частина вартості, придбана з податковим кредитом» and no share, when
/// the history of the asset gives none.
pub const SHARE_REQUIRED: &str = "Вкажіть «Частка з податковим кредитом, %»: поліпшень цього об'єкта з податковим кредитом програма не знайшла";

/// The error for a share outside 0–100 %.
pub const SHARE_RANGE: &str = "частка з податковим кредитом — від 0 до 100 %";

/// Whether a typed share is outside 0–100 %.
pub fn share_out_of_range(share: Option<Percent>) -> bool {
    share.is_some_and(|s| s.is_negative() || s > Percent::HUNDRED)
}

/// The use of п. 198.5 ПКУ that a row of a sale gives by its rate without VAT; `None` if there are
/// no compensating liabilities to consider (a taxable or a zero rate).
pub fn use_of(line: &DisposalLine) -> Option<Use> {
    use_of_rate(line.vat_rate)
}

/// [`use_of`] of a rate.
pub fn use_of_rate(rate: Option<VatRate>) -> Option<Use> {
    Use::of_supply_rate(rate)
}

/// The date of the first posted «Надходження необоротних активів» of `asset`, if `org` was not a
/// VAT payer on that date: the asset was bought before the registration as a VAT payer, so there
/// was no right to the tax credit and nothing to compensate. The letter of абз. 1 п. 198.5 ПКУ
/// names no condition of the credit for a purchase after 01.07.2015, which an audit may argue, so
/// the sale warns ([`before_registration_text`]). `None` if the first receipt was a payer's, or
/// there is no receipt (an opening balance, an own construction: the accountant tells).
pub fn bought_before_registration(
    ctx: &dyn BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
) -> Result<Option<Date>> {
    let Some(first) = receipts_of(ctx, org, asset)?.into_iter().next() else {
        return Ok(None);
    };
    Ok((!ctx.is_vat_payer(org, first.date)?).then_some(first.date))
}

/// The warning of a [`use_of`] row of an asset bought on `bought`, before the registration as a VAT
/// payer ([`bought_before_registration`]). With «ПДВ при придбанні» «Без ПЗ…» (or blank) there are
/// no liabilities by the accepted reading, and the text names the risk of the letter (`risk`: the
/// base × 20 %). With a rate chosen, the liabilities by the letter exceed the VAT of the purchase.
pub fn before_registration_text(bought: Date, charged: bool, risk: Option<Amount>) -> String {
    let date = kernel::format_date_ua(bought);
    if charged {
        return format!(
            "Об'єкт придбано {date}, до реєстрації організації платником ПДВ: податкового кредиту за ним не було. Обрано «ПДВ при придбанні» зі ставкою — ПЗ за п. 198.5 ПКУ нараховано за буквою абз. 1 з балансової вартості, в яку входить і сплачений при купівлі ПДВ. За прийнятим тлумаченням за таким об'єктом ПЗ не нараховуються: оберіть «Без ПЗ за п. 198.5 ПКУ»"
        );
    }
    let risk = match risk {
        Some(vat) => format!(" (у цьому рядку — {})", crate::domain::text::fmt_uah(vat)),
        None => String::new(),
    };
    format!(
        "Об'єкт придбано {date}, до реєстрації організації платником ПДВ: права на податковий кредит не було, тож ПЗ за п. 198.5 ПКУ не нараховано. Абз. 1 п. 198.5 умови про податковий кредит для придбаного після 01.07.2015 не ставить, роз'яснення ДПС саме про такий об'єкт немає — перевірка може донарахувати ПЗ з балансової вартості за ставкою 20 %{risk}"
    )
}

/// The warning of a row of an untaxed use, on `date`, of a `card` bought before the registration as
/// a VAT payer, with the residual value at the start of the month `floor` and the row's `choice`
/// (`None` if blank). An asset improved after the registration with the tax credit
/// ([`super::credit_share::improved_share`]) gets [`improved_text`]; others get
/// [`before_registration_text`]. `None` if it was not bought before the registration, or for «Без
/// ПЗ» of an asset whose liabilities were already charged (that warning is [`charged_text`]). The
/// code from the catalogue comes with the text: the caller puts the row in it.
pub fn registration_warning(
    ctx: &dyn PostingReads,
    rates: &VatRates,
    (org, card, date): (&Id, &AssetCard, Date),
    floor: Amount,
    choice: Option<Choice>,
) -> Result<Option<(AssetsNotice, String)>> {
    let asset = card.id;
    let Some(bought) = bought_before_registration(ctx, org, asset)? else {
        return Ok(None);
    };
    let input = choice.map(|c| c.input);
    if let Some(share) = super::credit_share::improved_share(ctx, org, card, date)? {
        if input == Some(InputVat::None) && charged_before(ctx, org, asset, date, None)?.is_some() {
            return Ok(None);
        }
        // Uses the row's own share if it was corrected.
        let share = match choice {
            Some(Choice {
                input: InputVat::CreditShare,
                share: Some(own),
            }) => own,
            Some(_) | None => share,
        };
        let vat = |base: Amount| vat_on(rates, base, Some(VatRate::Twenty));
        let sums = Sums {
            share,
            part: vat(share_base(floor, share)),
            whole: vat(floor),
        };
        return Ok(Some((
            AssetsNotice::ImprovedAfterVatRegistration,
            improved_text(bought, input, &sums),
        )));
    }
    let charged = input.and_then(InputVat::rate).is_some();
    let risk = if charged {
        None
    } else {
        liability(rates, floor, VatRate::Twenty).map(|(_, v)| v)
    };
    Ok(Some((
        AssetsNotice::BoughtBeforeVatRegistration,
        before_registration_text(bought, charged, risk),
    )))
}

/// The sums of [`improved_text`]: the share with the tax credit, the liabilities on that share of
/// the residual value and on the whole of it (20 %).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sums {
    pub share: Percent,
    pub part: Amount,
    pub whole: Amount,
}

/// The warning of a row of an asset bought on `bought`, before the registration as a VAT payer, and
/// improved after it with the tax credit. It states the liabilities on the share of the improvement
/// and the position of the tax service on the whole residual value (ЗІР 101.16 № 42274: the letter
/// of п. 189.1 ПКУ, not a norm); the choice of the base stays in the row. `input` is the row's
/// choice (`None` if blank).
pub fn improved_text(bought: Date, input: Option<InputVat>, s: &Sums) -> String {
    let date = kernel::format_date_ua(bought);
    let (share, part, whole) = (
        s.share.format_ua(),
        crate::domain::text::fmt_uah(s.part),
        crate::domain::text::fmt_uah(s.whole),
    );
    let head = format!(
        "Об'єкт придбано {date}, до реєстрації організації платником ПДВ, і поліпшено після неї з податковим кредитом"
    );
    match input {
        Some(InputVat::CreditShare) => format!(
            "{head}: ПЗ за п. 198.5 ПКУ нараховано лише з частини залишкової вартості, що припадає на поліпшення з податковим кредитом ({share}), — {part} (системне тлумачення п. 198.3, 198.5 і 189.1 ПКУ). За буквою п. 189.1 ПКУ база — уся балансова (залишкова) вартість на початок місяця, ПЗ були б {whole}; так вважає й ДПС (ЗІР, категорія 101.16, № 42274), тож перевірка може їх вимагати. Щоб нарахувати ПЗ з усієї вартості, оберіть «З ПДВ 20 %»"
        ),
        Some(InputVat::Vat20 | InputVat::Vat7 | InputVat::Vat14) => format!(
            "{head}. Обрано «ПДВ при придбанні» зі ставкою — ПЗ за п. 198.5 ПКУ нараховано з усієї залишкової вартості на початок місяця: {whole} (буква п. 189.1 ПКУ; ЗІР, категорія 101.16, № 42274). За системним тлумаченням п. 198.3, 198.5 і 189.1 ПКУ ПЗ нараховуються лише з частки залишкової вартості, що припадає на поліпшення з податковим кредитом ({share}): {part} — оберіть «{}»",
            InputVat::CreditShare.label()
        ),
        Some(InputVat::None) | None => format!(
            "{head}. Обрано «Без ПЗ за п. 198.5 ПКУ» — податковий кредит за поліпшенням не компенсовано. За системним тлумаченням п. 198.3, 198.5 і 189.1 ПКУ ПЗ нараховуються з частки залишкової вартості, що припадає на поліпшення з податковим кредитом ({share}): {part} — оберіть «{}»; за буквою п. 189.1 ПКУ (ЗІР, категорія 101.16, № 42274) — з усієї залишкової вартості: {whole}",
            InputVat::CreditShare.label()
        ),
    }
}

/// The refusal of a row of [`use_of`] of a VAT payer without «ПДВ при придбанні».
pub const INPUT_VAT_REQUIRED: &str = "Вкажіть «ПДВ при придбанні»: об'єкт, придбаний або виготовлений з ПДВ, який продають звільнено від ПДВ чи в операції, що не є об'єктом оподаткування, дає податкові зобов'язання за п. 198.5 ПКУ";

/// The liabilities of a row: `(base, VAT)` at the rate of the purchase `rate`; `None` for a base
/// that is not positive (a fully depreciated asset).
pub fn liability(rates: &VatRates, base: Amount, rate: VatRate) -> Option<(Amount, Amount)> {
    if !base.is_positive() {
        return None;
    }
    let vat = vat_on(rates, base, Some(rate));
    (!vat.is_zero()).then_some((base, vat))
}

/// Adds the entry and the event of the compensating liabilities of the sale of one asset: Dt 949
/// [the expense item] Ct 641 and the `vat_events` of the use.
pub fn post(
    ctx: &dyn PostingReads,
    rates: &VatRates,
    set: &mut MovementSet,
    (card, use_, rate): (&AssetCard, Use, VatRate),
    base: Amount,
    acquisition: Acquisition,
) -> Result<()> {
    let operation = match use_ {
        Use::Exempt => "звільнений від оподаткування",
        Use::NotObject | Use::NonBusiness => "що не є об'єктом оподаткування",
    };
    post_of(
        ctx,
        rates,
        set,
        (card, use_, rate),
        base,
        (DISPOSAL, &format!("продаж, {operation}")),
        acquisition,
    )
}

/// [`post`] of any document of the module (`doc_type`) with the text of the operation `what`
/// («продаж, звільнений від оподаткування», «початок використання в …»).
pub fn post_of(
    ctx: &dyn PostingReads,
    rates: &VatRates,
    set: &mut MovementSet,
    (card, use_, rate): (&AssetCard, Use, VatRate),
    base: Amount,
    (doc_type, what): (&'static str, &str),
    acquisition: Acquisition,
) -> Result<()> {
    let item = ctx
        .catalog_by_code(ExpenseItem::CODE, COMPENSATING_ITEM)?
        .map(|i| i.id.to_string());
    post_on(
        ctx,
        rates,
        set,
        (card, use_, rate),
        (base, acquisition),
        (doc_type, &format!("{}: {what}", use_.norm())),
        (acc::OTHER_OPERATING_EXPENSE_ITEMS.code(), item),
    )
}

/// [`post_of`] on the debit `account` with its subconto `item` (947 for a shortage, 976 for a
/// low-value asset written off, [`super::non_business`]); `norm_what` is the norm and the operation
/// in the text of the entry («пп. «г» п. 198.5 ПКУ: нестача»); the base comes with what графа 2 of
/// the consolidated tax invoice names ([`Acquisition`]).
pub fn post_on(
    ctx: &dyn PostingReads,
    rates: &VatRates,
    set: &mut MovementSet,
    (card, use_, rate): (&AssetCard, Use, VatRate),
    (base, acquisition): (Amount, Acquisition),
    (doc_type, norm_what): (&'static str, &str),
    (account, item): (&str, Option<String>),
) -> Result<()> {
    let Some((base, vat)) = liability(rates, base, rate) else {
        return Ok(());
    };
    let tax = vat::liability::vat_tax_id(ctx)?;
    set.entry(vat::liability::direct(
        GlEntry::between(
            engine::typed::Account::parse(account, &ctx.chart()?)?,
            acc::TAX_LIABILITIES.account(),
            vat,
        )
        .dr_subs(item)
        .content(format!(
            "Податкові зобов'язання з ПДВ за {norm_what}, {}",
            card.title()
        )),
        tax.as_deref(),
    ));
    // Records for the consolidated tax invoice the rate, the base, the asset and what its графа 2
    // names ([`Acquisition`]).
    let receipts = acquisition.receipts;
    let attrs = engine::vat::attrs::VatEventAttrs {
        vat_rate: Some(rate),
        doc_type: Some(doc_type.to_string()),
        base: Some(base),
        asset: Some(card.id.id()),
        receipts: (!receipts.is_empty()).then_some(receipts),
        acquisition_invoice: acquisition.manual,
        ..Default::default()
    };
    set.movement(
        VatEvent::out(use_.event().code())
            .amounts(base + vat, vat)
            .rate(rates, rate.code())
            .attrs(attrs)
            .movement(),
    );
    Ok(())
}
