//! A vacation of a person who is not an employee. Only a labour contract gives the right to a
//! vacation (ч. 1 ст. 2 Закону «Про відпустки»). A civil-law contract gives none, and the labour
//! law does not cover a gig contract at all (ч. 4 ст. 3 КЗпП): a gig specialist has the annual paid
//! break of ч. 4 ст. 21 Закону № 1667-IX, which the act of the work pays.

use engine::prelude::*;
use engine::typed::TypedRow;

use super::VacationHeader;
use crate::hr::documents::common::load_employee_opt;
use crate::hr::model::catalogs::employee::EmploymentType;

/// Why the vacation of `doc` has no ground and what to do instead; `None`: an employee.
pub(super) fn no_right(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<FieldError>> {
    let Some(emp) = load_employee_opt(ctx, doc)? else {
        return Ok(None);
    };
    let text = match emp.employment {
        EmploymentType::Main | EmploymentType::InternalCombo | EmploymentType::ExternalCombo => {
            return Ok(None);
        }
        EmploymentType::Gph => format!(
            "«{}» працює за договором ЦПХ, а право на відпустку мають лише працівники за трудовим договором (ст. 2 Закону «Про відпустки»). Винагороду оформіть документом «Акт виконаних робіт». Якщо договір трудовий, виправте «Вид зайнятості» в картці працівника",
            emp.name
        ),
        EmploymentType::Gig => format!(
            "«{}» — гіг-спеціаліст: законодавство про працю на гіг-контракт не поширюється (ч. 4 ст. 3 КЗпП), замість відпустки він має щорічну оплачувану перерву — 17 робочих днів, якщо контракт не дає більше (ч. 4 ст. 21 Закону № 1667-IX). Дні й оплату перерви внесіть у документ «Акт виконаних робіт», таблиця «Оплата щорічної перерви гіг-спеціаліста»",
            emp.name
        ),
    };
    Ok(Some(VacationHeader::F.employee.error(text)))
}

/// Whether the vacation of this person is posted already: it is posted again with a warning, so
/// that a book kept earlier, or before the card got another kind of employment, stands.
pub(super) fn posted_before(ctx: &dyn engine::PostingReads, doc: &Document) -> Result<bool> {
    let f = VacationHeader::F.employee;
    Ok(match ctx.document_opt(&doc.id)? {
        Some(stored) => stored.is_posted() && stored.header.read(f)? == doc.header.read(f)?,
        None => false,
    })
}
