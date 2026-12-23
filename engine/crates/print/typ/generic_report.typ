// generic_report — «Звіт (загальна форма)»: any report result.
// Data: print::generic::GenericReport. Landscape when the report has more than 6 columns.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#let register = d.at("register", default: none)
#if present(register) and present(register.org) {
  block(below: 6pt, text(size: base-size, register.org))
} else if present(d.org) { org-line(d.org) }
#doc-title(d.title, subtitle: d.subtitle)
#info(..d.params.map(p => (p.at(0), p.at(1))))

#if d.empty {
  note("Немає даних за вказаними параметрами.")
}
#data-table(d.table)
// a register of accounting: when it was drawn up and the signatures
#if present(register) {
  block(above: 8pt, below: 8pt, text(size: base-size, register.generated))
  signatures(register.signatures, columns: 2)
}
