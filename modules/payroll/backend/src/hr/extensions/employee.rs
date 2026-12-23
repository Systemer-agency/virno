//! Extends the core card `employee` (`engine::people`) with the employment, the pay, the work
//! schedule and the vacation rights of the payroll and the personnel records: two parts in their
//! places on the card ([`EmployeeJob`] after «РНОКПП», and [`EmployeeTerms`] at the end with the
//! table of the vacation rights), the normalization and the checks of the card, its places in
//! «Кадри» and «Зарплата», and the documents and the contracts of its «Кадрова історія». The fields
//! and the rules are in `crate::hr::model::catalogs::employee`.

use engine::extension::{
    Anchor, Checks, Draft, ExtDecl, ExtRow, Extension, Of, Phase, Read, TargetField,
};
use engine::kinds::Employee;
use engine::meta::RelatedMeta;
use engine::people::EmployeeData;
use engine::prelude::*;
use engine::typed::NoTables;

use crate::hr::documents::common::PersonFields;
use crate::hr::model::catalogs::employee::{
    EMPLOYEE_RELATED, EmployeeJob, EmployeeTables, EmployeeTerms, MAIN_RECORD, employee_errors,
    employee_warnings, terms_fill,
};

/// The kind of employment and the main record of a combined job: after «РНОКПП» of the card.
impl Extension for EmployeeJob {
    type On = Of<Employee>;
    type Fields = Self;
    type Tables = NoTables;
    const ANCHOR: Anchor = Anchor::After(EmployeeData::F.rnokpp.name());
}

/// The terms, the pay, the taxes, the accounts and the vacation rights: the end of the card.
impl Extension for EmployeeTerms {
    type On = Of<Employee>;
    type Fields = Self;
    type Tables = EmployeeTables;
    /// The core card's РНОКПП (one main place of work per person) and «Основне місце роботи» of
    /// [`EmployeeJob`]: the errors of the payroll rules come in the order of the rules.
    const GUARDS: &'static [TargetField<Of<Employee>>] =
        &[TargetField::owner(EmployeeData::F.rnokpp), MAIN_RECORD];

    /// Places the card in «Кадри» and «Зарплата» and shows the employee's personnel documents and
    /// civil-law contracts on the card.
    fn declare(d: &mut ExtDecl<'_, Self>) {
        d.place(Placement::new("hr", "catalogs", 10))
            .place(Placement::new("payroll", "catalogs", 20));
        let employee = PersonFields::F.employee.name();
        for (document, code) in EMPLOYEE_RELATED {
            d.related(if *document {
                RelatedMeta::document(code, employee, "")
            } else {
                RelatedMeta::catalog(code, employee, "")
            });
        }
    }

    fn fill(r: &dyn PostingReads, on: &Read<Self>, ext: &mut ExtRow<'_, Self>) -> Result<()> {
        terms_fill(r, &on.item, ext)
    }

    /// Warnings about the vacation rights and about a hire made by the card alone, in every
    /// response.
    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if phase == Phase::Edit {
            for n in employee_warnings(r, &on.item)? {
                out.notice(n);
            }
        }
        Ok(())
    }

    /// Runs the payroll rules when the card is saved; the rule of one main place of work per person
    /// reads the other cards of the organization.
    fn check_books(
        r: &dyn PostingReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        match phase {
            Phase::Commit => employee_errors(r, &on.item, out),
            Phase::Edit | Phase::Withdraw => Ok(()),
        }
    }
}
