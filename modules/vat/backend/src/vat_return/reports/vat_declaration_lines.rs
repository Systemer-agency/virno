//! Report `vat.declaration_lines` «Розшифровка декларації з ПДВ».

use engine::prelude::*;
use engine::report::{
    ColumnKey, Params, month_label, params_object, period_params, period_subtitle,
};

use crate::vat_return::domain::lines::Line;

/// «Розшифровка декларації з ПДВ»: every line of the return of a month (наказ № 21 у ред. наказу
/// № 400) with the documents its sums come from, both rounded and exact. Drills down from a
/// document row to the document, and from a line to the register report.
pub struct DeclarationLines;

const LINE: ColumnKey<String> = ColumnKey::flow("line");
const LABEL: ColumnKey<String> = ColumnKey::flow("label");
const COUNTERPARTY: ColumnKey<String> = ColumnKey::flow("counterparty");
const BASE: ColumnKey<Amount> = ColumnKey::flow("base");
const VAT: ColumnKey<Amount> = ColumnKey::flow("vat");
const EXACT_BASE: ColumnKey<Amount> = ColumnKey::flow("exactBase");
const EXACT_VAT: ColumnKey<Amount> = ColumnKey::flow("exactVat");

/// A document behind a line: `(recorder, base, vat)`.
type Source = (Id, Amount, Amount);

/// Sources of the leaf lines of a month: `line → [(recorder, base, vat)]`.
fn line_sources(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<std::collections::BTreeMap<Line, Vec<Source>>> {
    use crate::registers::vat_invoices::{InvoiceDirection, InvoiceKind, VatInvoiceRecord};
    use crate::vat_return::domain::lines::{
        L2_1, L2_2, L2_3_1, L3, L5, L5_1, L10_4, L11_1, L14, L15,
    };
    use crate::vat_return::queries::declaration::{
        customs_line, export_line, export_of, in_line, incoming_adjustments, issued_adjustments,
        line15, out_line,
    };
    use engine::typed::RegisterRecord;
    let mut out: std::collections::BTreeMap<Line, Vec<Source>> = Default::default();
    let mut push = |line: Line, id: Id, base: Amount, vat: Amount| {
        let list = out.entry(line).or_default();
        match list.iter_mut().find(|(r, _, _)| *r == id) {
            Some(e) => {
                e.1 += base;
                e.2 += vat;
            }
            None => list.push((id, base, vat)),
        }
    };
    let f = VatInvoiceRecord::F;
    for direction in [InvoiceDirection::Out, InvoiceDirection::In] {
        for m in ctx.movements(
            &MovementQuery::new(crate::registers::vat_invoices::REGISTER, *org)
                .filter(
                    DimFilter::new()
                        .dim(f.direction, &direction)
                        .dim(f.kind, &InvoiceKind::Invoice),
                )
                .after(MomentBound::start_of_day(period.first_day()))
                .through(MomentBound::end_of_day(period.last_day())),
        )? {
            let rec = VatInvoiceRecord::from_movement(&m)?;
            let (base, vat) = if m.sign < 0 {
                (-rec.base, -rec.vat)
            } else {
                (rec.base, rec.vat)
            };
            let line = match direction {
                // The export lines 2.2 / 2.3.x by the reason type, as the return.
                InvoiceDirection::Out => {
                    match export_of(ctx, &m.recorder_id)?.and_then(|e| export_line(e, rec.rate)) {
                        Some(line) => Some(line),
                        None => out_line(rec.basis, rec.rate),
                    }
                }
                InvoiceDirection::In => in_line(rec.basis, rec.rate),
            };
            if let Some(line) = line {
                let volume_only = [&L2_1, &L2_2, &L2_3_1, &L3, &L5, &L10_4].contains(&&line);
                let vat = if volume_only { Amount::ZERO } else { vat };
                // The exempt supplies of line 5 are also line 5.1 (ст. 197 ПКУ).
                let exempt = line == L5;
                push(line, m.recorder_id, base, vat);
                if exempt {
                    push(L5_1, m.recorder_id, base, Amount::ZERO);
                }
            }
        }
    }
    // Adds the tax credit without a tax invoice (п. 201.11 ПКУ: a ticket, a hotel bill, a receipt
    // of an advance report) to lines 10.1–10.3 by rate, as the return does (`figures`); without it
    // the report would differ from line 10.1.
    for c in crate::vat_return::queries::declaration::document_credit::document_credits(
        ctx, org, period,
    )? {
        if let Some(line) = in_line(crate::registers::vat_invoices::InvoiceBasis::Other, c.rate)
            && line != L10_4
        {
            push(line, c.recorder, c.base, c.vat);
        }
    }
    // Purchases from non-payers (Порядок № 21, розд. V п. 4 пп. 1): line 10.4.
    for (id, volume) in
        crate::vat_return::queries::declaration::untaxed_purchases(ctx, org, period)?
    {
        push(L10_4, id, volume, Amount::ZERO);
    }
    // Not an object of VAT (ст. 196, п. 186.2–186.3 ПКУ): line 5 from the sales documents.
    for (id, base) in
        crate::vat_return::queries::declaration::not_object_supplies(ctx, org, period)?
    {
        push(L5, id, base, Amount::ZERO);
    }
    let (counted, _) = issued_adjustments(ctx, org, period)?;
    for (id, line, base, vat) in counted {
        for l in crate::vat_return::domain::lines::adjustment_lines(&line) {
            push(l, id, base, vat);
        }
    }
    for (id, line, base, vat) in incoming_adjustments(ctx, org, period)? {
        push(line, id, base, vat);
    }
    // The decreases of the credit without the supplier's adjustment registered by the filing: line
    // 15 — the document of the decrease; the adjustments of the period registered by the filing —
    // line 14; the ones that repeat an earlier return are no part of this one.
    for r in line15::return_credit(ctx, org, period)? {
        for (id, base, vat) in &r.excluded {
            push(L14, *id, *base, *vat);
        }
        for (id, base, vat) in &r.registered {
            push(L14, *id, -*base, -*vat);
        }
        let (base, vat) = r.line15();
        if let Some(m) = r.moves.last()
            && !(base.is_zero() && vat.is_zero())
        {
            push(L15, m.recorder, -base, -vat);
        }
        for d in &r.nomenclature {
            push(L15, d.receipt, Amount::ZERO, -d.vat);
        }
    }
    // Line 15 of the payables written off, under the option that corrects the credit.
    for (_, p) in crate::vat_return::queries::declaration::write_off::parts_under(
        ctx,
        org,
        period,
        crate::model::policy::PayableWriteOff::Line15,
    )? {
        push(L15, p.recorder, -p.base, -p.vat);
    }
    // Adds the customs VAT of every module that provides it (`Many`; with no provider, no line
    // comes from customs).
    for customs in ctx.app().contributions::<dyn engine::ports::ImportVat>() {
        for m in customs
            .item()
            .movements(ctx, org, Some(period.first_day()), period.last_day())?
        {
            // The port gives the rate as a rate code; any other code has no line.
            if let Some(line) = engine::vat::VatRate::parse(&m.rate).and_then(customs_line) {
                push(line, m.recorder, m.base, m.vat);
            }
        }
    }
    for (id, vat) in crate::queries::customs::manual_entries(
        ctx,
        org,
        Some(period.first_day()),
        period.last_day(),
    )? {
        push(L11_1, id, Amount::ZERO, vat);
    }
    // An adjustment an earlier return showed whole leaves nothing.
    for docs in out.values_mut() {
        docs.retain(|(_, base, vat)| !(base.is_zero() && vat.is_zero()));
    }
    Ok(out)
}

impl Report for DeclarationLines {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("vat.declaration_lines", "Розшифровка декларації з ПДВ")
            .params(period_params())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = params_object(params)?;
        let p = Params(&p);
        let org = p.org()?;
        let (from, to) = p.range()?;
        // Each reporting period has its own return: a month, or a quarter for a ФОП (п. 202.1,
        // 202.3 ПКУ). A range of several periods shows each of them under its own heading, not
        // silently just the first one, and a month inside a quarter shows its quarter.
        let mut periods: Vec<(Period, engine::tax_profile::VatReturnPeriod)> = Vec::new();
        let mut m = Period::of(from);
        while m.first_day() <= to {
            // A month inside the quarter of a ФОП shows its quarter.
            let s = match engine::tax_profile::vat_return_of_month(ctx, &org, m)? {
                engine::tax_profile::ReturnOfMonth::Return(s)
                | engine::tax_profile::ReturnOfMonth::InsideOf(s) => s,
            };
            if !periods.iter().any(|(_, p)| *p == s) {
                periods.push((s.key_month(), s));
            }
            m = m.next();
        }
        let several = periods.len() > 1;
        let subtitle = match periods.as_slice() {
            [(_, only)] => format!("за {} (наказ № 21 у ред. наказу № 400)", only.label()),
            _ => format!(
                "за {} за звітними періодами (наказ № 21 у ред. наказу № 400)",
                period_subtitle(from, to)
            ),
        };
        let mut r = ReportResult::new(
            "Розшифровка декларації з ПДВ",
            subtitle,
            vec![
                LINE.column("Рядок"),
                LABEL.column("Зміст"),
                COUNTERPARTY.column("Контрагент"),
                BASE.column("Обсяг (колонка А), грн"),
                VAT.column("ПДВ (колонка Б), грн"),
                EXACT_BASE.column("Обсяг з копійками"),
                EXACT_VAT.column("ПДВ з копійками"),
            ],
        );
        if several {
            r.notice(engine::notice::Notice::new(
                crate::rules::VatReturnNotice::SeveralReturnPeriods,
                format!(
                    "Декларація з ПДВ подається за звітний період — календарний місяць, а ФОП, що обрав квартал, — за квартал (п. 202.1, 202.3 ПКУ): рядки показано окремо за кожен з {} звітних періодів. «До сплати» — сума рядків 18 усіх періодів, «До перенесення» — рядок 21 останнього",
                    periods.len()
                ),
            ));
        }
        let mut payable = Amount::ZERO;
        let mut refundable = Amount::ZERO;
        for (period, span) in periods {
            let decl = crate::vat_return::queries::declaration::build(ctx, &org, period, None)?;
            let mut sources: std::collections::BTreeMap<Line, Vec<Source>> = Default::default();
            for m in crate::vat_return::queries::declaration::months_of(&span) {
                for (line, docs) in line_sources(ctx, &org, m)? {
                    sources.entry(line).or_default().extend(docs);
                }
            }
            let level = u32::from(several);
            // Collects the rows of the month; a month without lines gets no heading.
            let mut rows = Vec::new();
            for l in &decl.lines {
                // saturate: a code that is not a line of the return has no sources
                let docs = Line::parse(&l.code).ok().and_then(|c| sources.get(&c));
                if l.base.is_zero() && l.vat.is_zero() && docs.is_none_or(|d| d.is_empty()) {
                    continue;
                }
                let row = ReportRow::new(level)
                    .put(&LINE, &l.code)
                    .put(&LABEL, &l.label)
                    .put(&BASE, &l.base)
                    .put(&VAT, &l.vat)
                    .put_opt(&EXACT_BASE, l.exact_base.as_ref())
                    .put_opt(&EXACT_VAT, l.exact_vat.as_ref());
                rows.push(row);
                for (id, base, vat) in docs.into_iter().flatten() {
                    // Takes the deal party of the document by its role (`settles`), as the journal
                    // does, not from a field named `counterparty`.
                    let doc = ctx.document_opt(id)?;
                    let party = match doc.as_ref() {
                        Some(d) => engine::document::party::deal_party_id(ctx.app(), d)?,
                        None => None,
                    };
                    let cp = match party {
                        Some(c) => ctx.repr(&c.to_string())?,
                        None => String::new(),
                    };
                    let drill = Drill::document(*id);
                    rows.push(
                        ReportRow::new(level + 1)
                            .put(&LABEL, &ctx.repr(&id.to_string())?)
                            .put(&COUNTERPARTY, &cp)
                            .put(&EXACT_BASE, base)
                            .put(&EXACT_VAT, vat)
                            .drill_row(LABEL.key(), &[EXACT_BASE.key(), EXACT_VAT.key()], &drill),
                    );
                }
            }
            if several && !rows.is_empty() {
                r.rows.push(ReportRow::new(0).style(RowStyle::Group).put(
                    &LABEL,
                    &match span.kind() {
                        engine::tax_profile::VatPeriodKind::Month => {
                            month_label(period.first_day())
                        }
                        engine::tax_profile::VatPeriodKind::Quarter => span.label(),
                    },
                ));
            }
            r.rows.extend(rows);
            payable += decl.payable;
            refundable = decl.refundable;
        }
        r.totals.put("payable", payable);
        r.totals.put("refundable", refundable);
        Ok(r)
    }
}
