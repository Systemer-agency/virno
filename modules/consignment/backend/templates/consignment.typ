// Shared body of the print forms of the module «Комісія і переробка»: `#import "/consignment.typ": *`.
// Data: mod_consignment::print::common::Form (Rust). Base blocks: /lib.typ.
#import "/lib.typ": *

/// A primary document of the module (Art. 9 of Law 996-XIV): the title with the number and the
/// date, the parties, the contract and the other requisites, the tables (one per section), the
/// totals, the amount in words and the signatures of both sides.
#let consignment-form(d) = {
  doc-title(d.title, number: d.number, date: d.date, subtitle: d.at("subtitle", default: none))
  parties(..d.parties.map(p => (p.at(0), p.at(1))))
  info(..d.info.map(i => (i.at(0), i.at(1))))
  for s in d.sections {
    if present(s.title) { section(s.title) }
    data-table(s.table)
  }
  keep({
    if d.totals.len() > 0 { totals(..d.totals.map(t => (t.at(0), t.at(1)))) }
    if present(d.words) { amount-words(d.words, label: d.wordsLabel, vat: d.at("vatWords", default: none)) }
    if present(d.comment) { info(("Коментар", d.comment)) }
    signatures(d.signatures, columns: 2)
    note(d.at("note", default: none))
  })
}
