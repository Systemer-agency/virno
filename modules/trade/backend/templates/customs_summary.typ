// customs_summary — «Довідка до митної декларації» (customs_declaration), landscape.
// Data: mod_trade::forms::CustomsSummary. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)

#grid(
  columns: (1fr, 1fr),
  column-gutter: 10mm,
  info(
    ("Митна декларація", d.declaration),
    ("Дата декларації", d.declarationDate),
    ("Митниця", d.customs),
    ("Рахунок розрахунків", d.account),
  ),
  info(
    ("Постачальник", d.supplier),
    ("Контракт", d.importContract),
    ("Надходження", d.receipt),
    ("Склад", d.warehouse),
    ("Валюта контракту", d.currency),
    ("Курс НБУ", d.rate),
  ),
)

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Усього митних платежів", vat: d.vatWords)
  if present(d.comment) { info(("Коментар", d.comment)) }
})

#if present(d.entries) {
  section("Бухгалтерські проводки")
  data-table(d.entries)
}

#signatures(d.signatures, columns: 2)
