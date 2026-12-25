//! Helpers shared by the module's returns: the parameters «Громада», «Починаючи з», «З урахуванням
//! уточнень з», the community's tax office, the amount cells, the lines of a clarification (п. 50.1
//! ПКУ) and the posted calculations of a quarter.

use chrono::{Datelike, NaiveDate};
use engine::notice::Notice;
use engine::prelude::*;
use regforms::forms::{Column, Dec0, Dec2, Fixed, Int, Tag};
use regforms::{DocState, FillRequest, Filled, FormPackage, PreviousForm};

use engine::typed::Kind;

use crate::model::catalogs::TerritorialCommunity;
use crate::model::objects::Community;
use crate::rules::notices::LocaltaxNotice;

/// Where the absence of an XSD for the new forms of the environmental and transport taxes was
/// checked: the register of electronic forms lists J0302006 and J0303604, the archive of all
/// schemas has no J0302007 or J0303605, and the directory of versions accepts both with no last
/// period.
pub const NEW_BLANK_XSD_CHECKED: &str = "реєстр електронних форм ДПС і архів усіх схем станом на 01.10.2026, довідник версій SPR_VER від 30.09.2026; перевірено 19.11.2026";

/// The number of the next annex (`HNUM`: 1, 2, …) after the annexes already filled.
pub fn next_annex_number<T>(annexes: &[T]) -> Result<u32> {
    let too_many = || Error::internal("забагато додатків декларації");
    u32::try_from(annexes.len())
        .map_err(|_| too_many())?
        .checked_add(1)
        .ok_or_else(too_many)
}

/// The parameter «Громада» of a declaration of the module.
pub fn community_param() -> FieldMeta {
    FieldMeta::reference(
        "community",
        "Територіальна громада",
        TerritorialCommunity::CODE,
    )
    .required()
    .hint("Декларацію подають окремо за кожною громадою — до контролюючого органу громади")
}

/// «Починаючи з» (нова ділянка, договір, об'єкт, автомобіль) і «з урахуванням уточнень з».
pub fn date_params() -> [FieldMeta; 2] {
    [
        FieldMeta::date("from", "Починаючи з")
            .hint("Дата нового об'єкта або договору протягом року"),
        FieldMeta::date("changesFrom", "З урахуванням уточнень з")
            .hint("Дата зміни для уточнюючої декларації"),
    ]
}

/// The request's community (`params.community`); error 1001 if not given.
pub fn community_of(
    ctx: &ReadCtx<'_>,
    req: &FillRequest,
    errors: &mut Vec<FieldError>,
) -> Result<Option<Community>> {
    let raw = req
        .params
        .get("community")
        .and_then(Value::as_str)
        // saturate: a detail the request does not give stays blank
        .unwrap_or("");
    if raw.trim().is_empty() {
        errors.push(FieldError::new(
            "params.community",
            "Оберіть територіальну громаду: декларацію подають окремо за кожною громадою, на території якої є об'єкти оподаткування",
        ));
        return Ok(None);
    }
    let Ok(id) = Id::parse(raw.trim()) else {
        errors.push(FieldError::new(
            "params.community",
            "Оберіть громаду з довідника «Територіальні громади»",
        ));
        return Ok(None);
    };
    match ctx.catalog_item_opt(&id)? {
        Some(item) if item.catalog_type == TerritorialCommunity::CODE => {
            Ok(Some(Community::from_item(&item)?))
        }
        _ => {
            errors.push(FieldError::new(
                "params.community",
                "Оберіть громаду з довідника «Територіальні громади»",
            ));
            Ok(None)
        }
    }
}

/// Files the package to the tax office of the community, or reports that the card of the
/// community has none (the package is still built for preview).
pub fn to_office_of(ctx: &ReadCtx<'_>, community: &Community, filled: Filled) -> Filled {
    let office = community
        .tax_office
        .map(|r| Value::String(r.id().to_string()));
    match regforms::taxpayer::tax_office_of(Some(ctx), office.as_ref()) {
        Ok(office) => filled.recipient(office),
        Err(problem) => filled.error(
            "community.taxOffice",
            problem.unwrap_or_else(|| {
                format!(
                    "У картці громади «{}» не вказано контролюючий орган, до якого подається декларація (за місцезнаходженням об'єктів): без нього не заповнити C_REG, C_RAJ, C_STI_ORIG і HSTI",
                    community.name
                )
            }),
        ),
    }
}

/// A date parameter of the request (`from`, `changesFrom`).
pub fn date_param(
    req: &FillRequest,
    name: &str,
    errors: &mut Vec<FieldError>,
) -> Option<NaiveDate> {
    let raw = req.params.get(name).and_then(Value::as_str)?;
    match NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d") {
        Ok(d) => Some(d),
        Err(_) => {
            errors.push(FieldError::new(
                format!("params.{name}"),
                format!("Дата «{raw}» має бути у форматі РРРР-ММ-ДД"),
            ));
            None
        }
    }
}

/// The «З урахуванням уточнень з» date of a clarifying return where the accountant left it empty:
/// the earliest date in `changes` (when an object of the return arose or ended) in the return's
/// year after the previous return was filed. This is the change of the object (ЗІР 111.05 № 39880,
/// 106.07 № 31297; примітка 4 до J0602008). The clarification is then about the change of the
/// object: the increase goes to рядок 5.1 without the fine of п. 50.1 ПКУ (п. 50.4 ПКУ). `None` if
/// this is not a clarifying return, nothing was filed before or there is no such change.
pub fn changes_after_filed(
    req: &FillRequest,
    changes: impl IntoIterator<Item = NaiveDate>,
) -> Option<NaiveDate> {
    if req.state != DocState::Clarifying {
        return None;
    }
    let filed = req.previous.as_ref()?.d_fill;
    let year = req.period.year_of().get();
    changes
        .into_iter()
        .filter(|d| *d > filed && d.year() == year)
        .min()
}

/// The warning for a «звітна нова» built after the last day for filing the annual return
/// (`package`, 20 February) when a return of the same community is already filed: the tax authority
/// expects a clarifying return with «з урахуванням уточнень з» set to the day the object arose
/// (`authority` is the ЗІР answer that says so). Before the last day, a «звітна нова» replaces the
/// filed one (п. 50.1 ПКУ), and there is no warning.
pub fn new_after_deadline_warning(
    ctx: &ReadCtx<'_>,
    req: &FillRequest,
    package: &FormPackage,
    authority: &str,
) -> Result<Option<Notice>> {
    if req.state != DocState::New || req.previous.is_none() {
        return Ok(None);
    }
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    let Some(deadline) = package.deadline_for(ctx, &cal, &req.period)? else {
        return Ok(None);
    };
    if regforms::filing::correction(deadline, req.today) != DocState::Clarifying {
        return Ok(None);
    }
    Ok(Some(Notice::new(
        LocaltaxNotice::NewAfterDeadline,
        format!(
            "Річну декларацію за цією громадою вже подано, а граничний строк її подання ({}) минув: за позицією ДПС (ЗІР, {authority}) про новий об'єкт подають «уточнюючу» декларацію, у якій «з урахуванням уточнень з» — дата виникнення права, а не «звітну нову». Збільшення через зміну об'єкта — у рядку 5.1, без штрафу (п. 50.4 ПКУ)",
            kernel::format_date_ua(deadline)
        ),
    )))
}

/// The day of a date for «починаючи з» (`HDAY2`) or «з урахуванням уточнень з» (`HDAY1`).
pub fn day_of(date: Option<NaiveDate>) -> Option<Int> {
    date.map(|d| Int::from(d.day()))
}

/// The month of such a date (`HMONTH2`, `HMONTH1`).
pub fn month_of(date: Option<NaiveDate>) -> Option<Int> {
    date.map(|d| Int::from(d.month()))
}

/// The month as a two-digit text (`DG0Month` of J0302108).
pub fn month_text_of(date: Option<NaiveDate>) -> Option<String> {
    date.map(|d| format!("{:02}", d.month()))
}

/// A form amount; zero is not written.
pub fn nonzero(a: Amount) -> Option<Dec2> {
    (!a.is_zero()).then(|| Dec2::from(a))
}

/// An amount cell; zero is not written.
pub fn put_amount(column: &mut Column<Dec2>, row: u32, a: Amount) {
    if !a.is_zero() {
        column.set(row, a);
    }
}

/// The value of a numeric column with `N` decimals (`DGdecimal4`: areas, rates): more decimals
/// is an error of the data, not a rounding (the form does not round).
pub fn fixed<const N: u32>(value: Decimal, what: &str) -> Result<Fixed<N>> {
    Fixed::<N>::exact(value).ok_or_else(|| {
        Error::business(format!(
            "{what} {value} має більше {N} знаків після коми: у декларації — не більше {N}"
        ))
    })
}

/// A whole number of hryvnias (`DGdecimal0`: the minimum wage, the surcharge of
/// пп. 266.7.1-1 ПКУ) as the module keeps it.
pub fn whole_uah(value: Decimal, what: &str) -> Result<Dec0> {
    Dec0::exact(value).ok_or_else(|| {
        Error::business(format!(
            "{what} {value} — не ціла кількість гривень: у декларації — ціле число"
        ))
    })
}

/// One column of the clarification lines (п. 50.1 ПКУ): the return's current total and the same
/// column of the lines «нараховано за даними раніше поданої декларації», «до збільшення» (split
/// under п. 50.4 ПКУ into the change of the object and the rest), «до зменшення» and the
/// self-correction fine.
pub struct ClarifyColumn<'a> {
    /// This return's total.
    pub current: Option<Dec2>,
    /// The same total in the previous return (its tag).
    pub filed: Tag<Dec2>,
    pub previous: &'a mut Option<Dec2>,
    pub increase: &'a mut Option<Dec2>,
    /// `[change of the object, the rest]`; `None` if the form has no split.
    pub split: Option<[&'a mut Option<Dec2>; 2]>,
    pub decrease: &'a mut Option<Dec2>,
    /// The column's fine; `None` if the column has none.
    pub fine: Option<&'a mut Option<Dec2>>,
    /// The payment deadline of the column's month (quarter), moved off a day off: the column is
    /// fined only if it passed before the day of the clarification. `None` if the column has no
    /// deadline of its own: the annual column (its fine is the sum of the fined columns) or a
    /// period before the deadline was in force.
    pub due: Option<NaiveDate>,
    /// Which part of the increase comes from the change of the objects ([`ObjectPart`]).
    pub object: ObjectPart,
}

/// The part of a column's increase that comes from the change of the objects (рядок 5.1, п. 50.4
/// ПКУ: no fine). The rest corrects an error (рядок 5.2 «рядок 5 − рядок 5.1», with the fine of
/// п. 50.1). The date «з урахуванням уточнень з» does not tell them apart: under примітка 4 to
/// J0602008 and J0302108 it is filled in both «у зв'язку з самостійним виявленням помилки» and «у
/// зв'язку із зміною об'єкта оподаткування».
#[derive(Debug, Clone, Copy)]
pub enum ObjectPart {
    /// The column's value computed again by the same rules on the objects as they stood when the
    /// return was filed. The part due to the change of the objects is `max(0, current − as filed)`,
    /// never more than the increase.
    AsFiled(Amount),
    /// The annual column: the sum of the parts of the other columns (months, quarters).
    SumOfColumns,
    /// Nothing: the whole increase corrects an error.
    Nothing,
}

/// The year cells of the clarification lines (`None`: the line has no year cell).
#[derive(Default)]
pub struct ClarifyYears<'a> {
    pub previous: Option<&'a mut Option<Int>>,
    pub increase: Option<&'a mut Option<Int>>,
    pub increase_other: Option<&'a mut Option<Int>>,
    pub decrease: Option<&'a mut Option<Int>>,
}

/// The self-correction fine of the return filed on `on` (п. 50.1 абз. 4 ПКУ), a share of the
/// understatement: in a clarifying return (пп. «а», the core norm
/// `tax_self_correction_penalty_rate`) and in a new reporting one (пп. «б»,
/// `tax_next_return_correction_penalty_rate`).
#[derive(Debug, Clone, Copy)]
pub struct SelfCorrectionFine {
    share: kernel::Share,
    /// The day the clarification is filed: a month (quarter) whose payment deadline is not before
    /// this day has no understatement yet.
    on: NaiveDate,
}

impl SelfCorrectionFine {
    pub fn of(ctx: &dyn PostingReads, state: DocState, on: NaiveDate) -> Result<Self> {
        use engine::norms::keys::{
            TAX_NEXT_RETURN_CORRECTION_PENALTY_RATE, TAX_SELF_CORRECTION_PENALTY_RATE,
            TAX_SELF_CORRECTION_RELIEF,
        };
        // Under пп. 69.38 підрозд. 10 розд. XX ПКУ, from 01.08.2023 until martial law ends,
        // self-correction carries no fine of п. 50.1 (the dated norm `tax_self_correction_relief`).
        let share = if TAX_SELF_CORRECTION_RELIEF.in_force(ctx, on)? {
            kernel::Share::ZERO
        } else if state == DocState::Clarifying {
            TAX_SELF_CORRECTION_PENALTY_RATE.on(ctx, on)?
        } else {
            TAX_NEXT_RETURN_CORRECTION_PENALTY_RATE.on(ctx, on)?
        };
        Ok(Self { share, on })
    }

    /// Whether a month (quarter) whose payment deadline is `due` is fined. п. 50.1 абз. 4 «а» ПКУ
    /// fines the understatement «минулих податкових періодів», a «штраф у розмірі трьох відсотків
    /// від такої суми» of the underpayment, and there is no underpayment before the payment
    /// deadline passes (примітка 27 до J0602008; ЗІР 111.05 № 39864 and 110.01 № 41437 say the
    /// same).
    fn falls_on(&self, due: Option<NaiveDate>) -> bool {
        due.is_some_and(|d| d < self.on)
    }

    /// The fine on `base`, in hryvnias with kopecks (zero during martial law, пп. 69.38).
    pub fn amount_of(&self, base: Amount) -> Amount {
        Amount::new(base.decimal() * self.share.value())
    }

    fn of_amount(&self, base: Amount) -> Option<Dec2> {
        nonzero(self.amount_of(base))
    }
}

/// Fills the clarification lines (п. 50.1 ПКУ): «нараховано за даними раніше поданої декларації»,
/// «до збільшення» (split by [`ObjectPart`] into the change of the objects, рядок 5.1, п. 50.4, and
/// the rest, рядок 5.2), «до зменшення» and the self-correction fine `fine`
/// ([`SelfCorrectionFine`]). The fine is a share of the rest of the columns whose payment deadline
/// passed before the clarification; for the annual column, of the sum of the rest of those columns.
/// Returns the base of the fine.
pub fn clarify(
    columns: Vec<ClarifyColumn<'_>>,
    years: ClarifyYears<'_>,
    prev: &PreviousForm,
    fine: &SelfCorrectionFine,
    year: i32,
) -> Result<FineBase> {
    let mut any_inc = false;
    let mut any_other = false;
    let mut any_dec = false;
    // The annual column sums the parts of the months (quarters), so it goes last.
    let (sums, parts): (Vec<_>, Vec<_>) = columns
        .into_iter()
        .partition(|c| matches!(c.object, ObjectPart::SumOfColumns));
    let mut object_sum = Amount::ZERO;
    // The base of the fine: the rest (рядок 5.2) of the columns whose payment deadline has passed.
    let mut base = FineBase::default();
    for c in parts.into_iter().chain(sums) {
        // An absent total is zero: the forms do not write zeros (the amounts of both files are
        // `DGdecimal2`: hryvnias with kopecks).
        let now = match c.current {
            Some(v) => Amount::new(v.decimal()),
            None => Amount::ZERO,
        };
        let was = prev
            .number(c.filed.name())
            .map(Amount::new)
            .map_err(|e| Error::internal(format!("попередня декларація: {e}")))?;
        *c.previous = nonzero(was);
        let diff = now - was;
        let mut other = Amount::ZERO;
        if diff.is_positive() {
            any_inc = true;
            *c.increase = nonzero(diff);
            let by_object = match c.object {
                ObjectPart::AsFiled(as_filed) => (now - as_filed).max_of(Amount::ZERO),
                ObjectPart::SumOfColumns => object_sum,
                ObjectPart::Nothing => Amount::ZERO,
            }
            .min_of(diff);
            if !matches!(c.object, ObjectPart::SumOfColumns) {
                object_sum += by_object;
            }
            other = diff - by_object;
            any_other |= other.is_positive();
            if let Some([object_line, other_line]) = c.split {
                *object_line = nonzero(by_object);
                *other_line = nonzero(other);
            }
        } else if diff.is_negative() {
            any_dec = true;
            *c.decrease = nonzero(-diff);
        }
        if let Some(cell) = c.fine {
            // The self-correction fine (п. 50.1 абз. 4 ПКУ) applies only to the correction of an
            // error (рядок 5.2) and only to months (quarters) whose payment deadline has passed.
            let fined = match c.object {
                ObjectPart::SumOfColumns => base.fined,
                ObjectPart::AsFiled(_) | ObjectPart::Nothing if fine.falls_on(c.due) => {
                    base.fined += other;
                    other
                }
                ObjectPart::AsFiled(_) | ObjectPart::Nothing => {
                    base.not_due += other;
                    Amount::ZERO
                }
            };
            *cell = fine.of_amount(fined);
        }
    }
    let year = Some(Int::from(year));
    for (cell, on) in [
        (years.previous, true),
        (years.increase, any_inc),
        (years.increase_other, any_other),
        (years.decrease, any_dec),
    ] {
        if on && let Some(cell) = cell {
            *cell = year.clone();
        }
    }
    Ok(base)
}

/// The rest (рядок 5.2) of the clarification columns that have a fine, split into the months
/// (quarters) whose payment deadline passed (fined) and those not due yet.
#[derive(Debug, Clone, Copy, Default)]
pub struct FineBase {
    pub fined: Amount,
    pub not_due: Amount,
}

/// Posted calculations of a quarter (the document date is the last day of the quarter).
pub fn quarter_docs<K: Kind>(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Document>> {
    let f = DocFilter {
        org: Some(*org),
        types: Some(vec![K::CODE.to_string()]),
        from: Some(from),
        to: Some(to),
        status: Some(DocStatus::Posted),
        ascending: true,
        ..Default::default()
    };
    Ok(ctx
        .all_documents(&f)?
        .into_iter()
        .filter(|d| !d.deletion_mark)
        .collect())
}
