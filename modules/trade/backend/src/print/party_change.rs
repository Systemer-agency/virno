//! The acts for a replacement of a party to an obligation (template `party_change_act.typ`): «Акт
//! переведення боргу», «Акт приймання-передачі права вимоги», «Бухгалтерська довідка про
//! перенесення розрахунків до правонаступника». They share one layout with the mandatory details of
//! a primary document (Закон № 996-XIV ст. 9 ч. 2; Положення № 88 п. 2.3): the title, the number
//! and the date, the parties with their codes, the basis (the agreement), the content and the
//! amount of the operation in figures and in words, the persons and their signatures.

use engine::prelude::*;
use print::data;
use print::data::Table;
use print::{format, words};

use super::common::director_signature;

/// The template of the acts.
const TEMPLATE: &str = include_str!("../../templates/party_change_act.typ");

/// A party to an act: its role in the obligation («Кредитор», «Первісний боржник») and who it is:
/// the organization (signs by its head) or a counterparty (signs by hand).
pub(crate) enum ActParty {
    Org(&'static str),
    Counterparty(&'static str, Id),
}

/// The contents of an act ([`build`]).
pub(crate) struct Act {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub parties: Vec<ActParty>,
    /// The agreement or the act of the reorganization (not printed if blank).
    pub basis: String,
    pub preamble: String,
    pub points: Vec<String>,
    pub table: Table,
    /// The amount of the operation and its label («Сума боргу»).
    pub total: (String, Amount),
    pub words_label: &'static str,
}

/// The print source of an act of `doc`, its amount in hryvnias.
pub(crate) fn build(ctx: &PrintCtx<'_>, doc: &Document, act: Act) -> Result<PrintSource> {
    let words = words::words_uah(act.total.1);
    build_in(ctx, doc, act, words)
}

/// The print source of an act of `doc` with the amount in words given as `words` (for an amount in
/// the currency of a contract, as in «Вимога про повернення переплати»).
pub(crate) fn build_in(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    act: Act,
    words: String,
) -> Result<PrintSource> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let mut parties = Vec::new();
    let mut signatures = Vec::new();
    for p in &act.parties {
        match p {
            ActParty::Org(role) => {
                parties.push(json!([role, org]));
                signatures.push(director_signature(&format!("{role} ({})", org.name), &org));
            }
            ActParty::Counterparty(role, id) => {
                let party = ctx.party(id, doc.date)?;
                signatures.push(data::signature(
                    &format!("{role} ({})", party.name),
                    "",
                    &engine::kernel::SignatoryName::BLANK,
                ));
                parties.push(json!([role, party]));
            }
        }
    }
    let mut table = act.table;
    table.fit_width(data::PORTRAIT_WIDTH_MM);
    let (total_label, amount) = act.total;
    let columns = signatures.len().clamp(1, 3);
    let data = json!({
        "frame": data::document_frame(ctx, doc, act.title),
        "title": act.title,
        "subtitle": act.subtitle,
        "number": doc.number,
        "date": format::date_long(doc.date),
        "parties": parties,
        "basis": act.basis,
        "preamble": act.preamble,
        "points": act.points,
        "lines": table.to_json(),
        "totals": [[total_label, format::amount(amount)]],
        "words": words,
        "wordsLabel": act.words_label,
        "signatures": signatures,
        "columns": columns,
        "comment": doc.comment,
    });
    Ok(PrintSource::new(
        TEMPLATE,
        data,
        data::document_file_name(act.title, doc),
    ))
}

/// The name of a party for the text of an act: the full name of the organization or of the
/// counterparty.
pub(crate) fn full_name(ctx: &PrintCtx<'_>, doc: &Document, party: &ActParty) -> Result<String> {
    Ok(match party {
        ActParty::Org(_) => ctx.organization(&doc.org, doc.date)?.full_name,
        ActParty::Counterparty(_, id) => ctx.party(id, doc.date)?.full_name,
    })
}
