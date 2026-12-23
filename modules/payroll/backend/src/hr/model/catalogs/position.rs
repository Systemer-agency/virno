//! The core card `position` (`engine::people`) extended with the profession of the classifier
//! ДК 003:2010, the salary range and the norms of the staffing table; the seeded positions.

/// The code of the core card and its field on the card of an employee.
pub use engine::people::{POSITION, POSITION_FIELD};

use engine::extension::Checks;
use engine::people::position::PositionData;
use engine::prelude::*;
use engine::typed::{CatalogFields, Ref, TypedRow};

use crate::hr::model::catalogs::profession::{Profession, ProfessionData};

/// The classifier profession that a position's code comes from. On the core card `position`, it
/// stands before «Код за Класифікатором професій».
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct PositionProfession {
    /// Д5 графа 13 depends on it, so the quick card of a new position (Ins in a picker) shows it
    /// next to the code, not behind «Усі реквізити».
    #[field(
        label = "Професія за класифікатором",
        hint = "Код КП заповнюється з професії (ДК 003:2010). У Д5 графа 13 — назва професії, графа 15 — назва посади; без професії в обидві йде назва посади",
        summary
    )]
    pub profession: Option<Ref<Profession>>,
}

/// The personnel data of a position: the end of the card.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct PositionHr {
    #[field(
        label = "Керівник підприємства або член виконавчого органу",
        default_value(json!(false)),
        hint = "Повідомлення про прийняття (J3001005) на таку посаду не подається: відомості ДПС отримує з ЄДР (постанова КМУ № 413). Посади з кодом КП 1210 вважаються такими й без позначки"
    )]
    pub organization_head: bool,
    /// Ч. 2 ст. 27 КЗпП limits the probation of «робітників» to one month but does not define them.
    /// ДК 003:2010 calls sections 6–8 workers, section 9 (найпростіші професії) is read the same
    /// way, and section 5 is mixed, so the accountant marks it.
    #[field(
        label = "Робітнича професія",
        default_value(json!(false)),
        hint = "Випробування робітників — не більше 1 місяця (ч. 2 ст. 27 КЗпП). Посади з кодом КП розділів 6–9 Класифікатора професій вважаються робітничими й без позначки; для розділу 5 (торгівля й послуги: продавець, кухар) позначку ставить бухгалтер"
    )]
    pub worker_profession: bool,
    #[field(label = "Оклад за штатним розписом")]
    pub base_salary: Option<Amount>,
    /// П. 10-2 Порядку № 1078 counts the CPI of a new hire from the month after the last raise of
    /// the position's salary. Without a staffing table the accountant enters that month here
    /// (otherwise the program takes the month of hire for a position that nobody held in this
    /// database, or the month of the budget law). The key is
    /// `crate::payroll::calc::indexation::POSITION_SALARY_MONTH`.
    #[field(
        label = "Місяць установлення (підвищення) окладу посади",
        hint = "Базовий місяць індексації новоприйнятих на цю посаду (п. 10-2 Порядку № 1078), коли штатного розпису в програмі немає. Порожньо — для посади, яку в базі ще ніхто не обіймав, — місяць прийняття, інакше — місяць закону про бюджет"
    )]
    pub salary_month: Option<Period>,
    #[field(label = "Посадова інструкція: завдання та обов'язки", ctor = text)]
    pub job_description: Option<String>,
    #[field(label = "Кваліфікаційні вимоги", ctor = text)]
    pub qualification: Option<String>,
}

/// The flag «Робітнича професія» of a position.
pub const WORKER_PROFESSION: &str = PositionHr::F.worker_profession.name();

/// Whether a position is a worker's position for ч. 2 ст. 27 КЗпП: its code in the Класифікатор
/// професій ДК 003:2010 is in sections 6–9 (розд. 4 класифікатора: 4.6–4.8 — «кваліфіковані
/// робітники», «робітники з обслуговування…»; 4.9 — найпростіші професії), or the accountant has
/// marked it (a worker profession of section 5).
pub fn is_worker_position(data: &Row) -> Result<bool> {
    Ok(classifier_code(data)?
        .trim()
        .starts_with(['6', '7', '8', '9'])
        || data.read(PositionHr::F.worker_profession)? == Some(true))
}

/// «Оклад за штатним розписом» of a position card, when positive.
pub fn base_salary(data: &Row) -> Result<Option<Amount>> {
    Ok(data
        .read(PositionHr::F.base_salary)?
        .filter(|a| a.is_positive()))
}

/// The classifier code of a position card (empty if blank).
pub fn classifier_code(data: &Row) -> Result<String> {
    data.read_or_default(PositionData::F.classifier_code)
}

/// «Керівник підприємства або член виконавчого органу» of a position card.
pub fn organization_head(data: &Row) -> Result<bool> {
    Ok(data.read(PositionHr::F.organization_head)? == Some(true))
}

/// The profession of a position card.
fn profession_of(item: &CatalogItem) -> Result<Option<Ref<Profession>>> {
    item.data.read(PositionProfession::F.profession)
}

/// The classifier code of a profession card.
fn kp_code(p: &CatalogItem) -> Result<String> {
    p.data.read_or_default(ProfessionData::F.kp_code)
}

/// The code of the rule that derives a position's «Код за Класифікатором професій»
/// ([`derive_kp_code`]).
pub const KP_CODE_RULE: &str = "payroll.positionKpCode";

/// Derives a position's «Код за Класифікатором професій» (hr-full §4.3): the code of its profession
/// in ДК 003:2010. Without a profession there is nothing to derive, so the code is typed. A code
/// typed over the derived one stays manual, and the card check rejects one that differs from the
/// profession ([`position_errors`]).
pub(crate) fn derive_kp_code(
    ctx: &engine::ReadCtx<'_>,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    let Some(pid) = s.id(PositionProfession::F.profession.name()) else {
        return Ok(None);
    };
    let code = match ctx.catalog_item_opt(&pid)? {
        Some(p) => kp_code(&p)?,
        None => return Ok(None),
    };
    Ok(Some(code)
        .filter(|c| !c.is_empty())
        .map(serde_json::Value::String))
}

/// The classifier code of a position with a profession is the code of the profession.
pub(crate) fn position_errors(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
    out: &mut Checks<PositionProfession>,
) -> Result<()> {
    if let Some(pid) = profession_of(item)?
        && let Some(p) = ctx.catalog_item_opt(&pid.id())?
    {
        let own = classifier_code(&item.data)?;
        let kp = kp_code(&p)?;
        if own != kp {
            out.error_on(
                PositionData::F.classifier_code,
                format!("Код {own} не відповідає професії «{}» ({kp})", p.name),
            );
        }
    }
    Ok(())
}

/// A position's name may differ from the professional title of its profession: Д5 puts the
/// professional title from the classifier in графа 13 and the position from the order in графа 15
/// (Порядок № 4, розд. II, підрозд. 2, п. 5: «графи 13, 14 — код класифікатора професій, професійна
/// назва роботи вибираються із довідника … ДК 003:2010; графа 15 — назва посади відповідає запису у
/// трудовій книжці»). J3001005 has no position at all. Without a profession, графа 13 gets the
/// position name, which is wrong if the name is not a professional title. The titles of ДК 003:2010
/// are Ukrainian, so a name with Latin letters («Senior Developer») gets a warning.
pub(crate) fn position_warnings(
    item: &CatalogItem,
    out: &mut Checks<PositionProfession>,
) -> Result<()> {
    let no_profession = profession_of(item)?.is_none();
    if no_profession && item.name.chars().any(|c| c.is_ascii_alphabetic()) {
        out.notice(engine::notice::Notice::on(
            crate::hr::rules::notices::HrCardNotice::PositionProfessionMissing,
            FieldError::new(
            PositionProfession::F.profession.name(),
            format!(
                "Оберіть професію за класифікатором ДК 003:2010: у Д5 графа 13 «Професійна назва роботи» — назва професії, а «{}» піде лише в графу 15 «Назва посади»",
                item.name
            ),
        )));
    }
    Ok(())
}

/// Seeded positions with their codes in the Класифікатор професій ДК 003:2010 (додаток Д5, графа
/// 14; наказ МФУ № 4): Директор (начальник, інший керівник) підприємства: 1210.1; Головний
/// бухгалтер: 1231; Бухгалтер: 3433; Менеджер (управитель): 1475.4 (менеджери (управителі) з питань
/// комерційної діяльності та управління; unverified: check against the position name in the
/// staffing table); Комірник: 4131.
pub const SEEDED_POSITIONS: [(&str, &str, &str); 5] = [
    ("director", "Директор", "1210.1"),
    ("chief_accountant", "Головний бухгалтер", "1231"),
    ("accountant", "Бухгалтер", "3433"),
    ("manager", "Менеджер", "1475.4"),
    ("storekeeper", "Комірник", "4131"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_salary_month_is_the_key_of_the_indexation() {
        assert_eq!(
            PositionHr::F.salary_month.name(),
            crate::payroll::calc::indexation::POSITION_SALARY_MONTH
        );
    }
}
