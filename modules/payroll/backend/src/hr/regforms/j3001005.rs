//! **J3001005**: «Повідомлення про прийняття працівника на роботу» (постанова КМУ від 17.06.2015
//! № 413, додаток 1 у ред. постанови № 184 від 21.02.2025), one per document `hr.hire`, submitted
//! to ДПС before the work starts.

use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use regforms::forms::{Int, J3001005, J3001005Required};
use regforms::{FillRequest, Filled, FormPackage};

use crate::hr::documents::common::TermsFields;
use crate::hr::documents::hire::{Hire, HireHeader};
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::person::PersonInfo;

pub fn fill_j3001005(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let id = req
        .doc_id
        .ok_or_else(|| Error::field("document", "Оберіть документ «Прийняття на роботу»"))?;
    let doc = ctx.document(&id)?;
    // J3001005 is the form of a legal entity. An individual entrepreneur files F3001005, the form
    // of an individual (електронні формати J/F3001005 до постанови № 413), whose XSD is not in the
    // program yet.
    if engine::core_catalogs::OrgKind::of(&ctx.catalog_item(&doc.org)?)?
        == engine::core_catalogs::OrgKind::Fop
    {
        return Err(Error::business(
            "Форма J3001005 — повідомлення юридичної особи. Фізична особа — підприємець подає форму фізичної особи F3001005; її XSD у програмі ще немає — повідомлення подається в Електронному кабінеті за даними документа «Прийняття на роботу»",
        ));
    }
    if doc.doc_type != Hire::CODE {
        return Err(Error::field(
            "document",
            "Повідомлення J3001005 складається на документ «Прийняття на роботу»",
        ));
    }
    let h = HireHeader::F;
    let emp = Employee::load(ctx, &doc.header.read_req(h.employee)?.id())?;
    let info = PersonInfo::of(ctx, &emp)?;
    let start = doc.header.read_req(h.start_date)?;
    let mut d = J3001005::new(J3001005Required {
        HPAGES: Int::from(1i64),
    });
    d.H01 = true;
    // графа 5: 1 is the main place of work, 2 a combined job (постанова № 413, додаток 1).
    let category = if emp.employment.is_combo() {
        2i64
    } else {
        1i64
    };
    d.T1RXXXXG5.set(1, Int::from(category));
    d.T1RXXXXG6S.set(1, info.rnokpp.as_str());
    d.T1RXXXXG81S.set(1, info.last_name.as_str());
    d.T1RXXXXG82S.set(1, info.first_name.as_str());
    if !info.middle_name.is_empty() {
        d.T1RXXXXG83S.set(1, info.middle_name.as_str());
    }
    d.T1RXXXXG9.set(1, Int::from(i64::from(info.citizen_ua)));
    d.T1RXXXXG10S.set(1, doc.number.as_str());
    d.T1RXXXXG11D.set(1, doc.date);
    d.T1RXXXXG12D.set(1, start);
    // The date the notice is formed (it must precede the start of the work).
    d.HFILL = Some(req.today);
    let mut filled = Filled::new(d);
    if req.today >= start {
        filled = filled.notice(engine::notice::Notice::new(crate::hr::rules::notices::HrDocNotice::HireNoticeLate, format!(
            "Повідомлення подається до початку роботи працівника ({}); подання {} — із запізненням (постанова КМУ № 413, ст. 265 КЗпП)",
            kernel::format_date_ua(start),
            kernel::format_date_ua(req.today)
        )));
    }
    if emp.employment.is_contractor() {
        return Err(Error::business(
            "Повідомлення про прийняття не подається на виконавців за договорами ЦПХ",
        ));
    }
    // постанова КМУ № 413, абз. 2 постановляючої частини (ред. № 41 від 07.01.2026): the notice is
    // submitted «крім повідомлення про прийняття на роботу члена виконавчого органу господарського
    // товариства, керівника підприємства, установи, організації», since ДПС gets these data from
    // the ЄДР (абз. 3). The head is a position of class 1210 of the Класифікатор професій
    // (керівники підприємств, установ та організацій) or one marked as the head (unverified: other
    // members of the executive body can only be marked by hand).
    if let Some(pos) = doc
        .header
        .read(TermsFields::F.position)?
        .map(|r| r.id())
        .or(emp.position)
        && let Some(item) = ctx.catalog_item_opt(&pos)?
        && (crate::hr::model::catalogs::position::organization_head(&item.data)?
            || crate::hr::model::catalogs::position::classifier_code(&item.data)?
                .trim()
                .starts_with("1210"))
    {
        filled = filled.notice(engine::notice::Notice::new(crate::hr::rules::notices::HrDocNotice::HireNoticeHeadNotSubmitted, format!(
            "Посада «{}» — керівник підприємства (член виконавчого органу): повідомлення про прийняття керівника до ДПС не подається, відомості надходять з ЄДР (постанова КМУ № 413)",
            item.name
        )));
    }
    Ok(filled)
}

/// Package of J3001005.
pub fn j3001005_package() -> FormPackage {
    FormPackage::new("J3001005")
        .title("Повідомлення про прийняття працівника на роботу")
        .norm("постанова КМУ від 17.06.2015 № 413, додаток 1 у ред. постанови від 21.02.2025 № 184")
        .periods(&[regforms::InYear::Month])
        .per_document(Hire::CODE)
        // A notice for every hire (постанова КМУ № 413: «до початку роботи працівника»), not one
        // document per month: a second hire in a month gets its own notice, not a «звітний новий»
        // that replaces the first one.
        .keyed_by_document()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_is_consistent_with_the_xsd() {
        assert_eq!(j3001005_package().problems(), Vec::<String>::new());
    }
}
