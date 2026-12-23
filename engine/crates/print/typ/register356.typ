// accounting_register_356 — «Регістр обліку (наказ № 356)»; general_ledger_book — «Головна книга».
// Data: print::registers. Наказ МФУ від 29.12.2000 № 356: п. 3 (реквізити, зокрема одиниця
// виміру), п. 4 (щомісяця, підписи виконавця і головного бухгалтера), п. 12 (Головна книга —
// сторінка на рахунок), п. 16 (формат А3).
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#let head() = {
  if present(d.org) { org-line(d.org) }
  doc-title(d.title, subtitle: d.period)
  if present(d.at("unit", default: none)) {
    align(right, block(above: 0pt, below: 4pt, text(size: small-size, d.unit)))
  }
  if present(d.note) {
    align(center, block(above: 0pt, below: 8pt, text(size: small-size + 0.5pt, fill: caption-fill, d.note)))
  }
}

#let page-breaks = d.at("pageBreaks", default: false) == true

#head()
#for (i, s) in d.sections.enumerate() {
  if page-breaks and i > 0 {
    pagebreak()
    head()
  }
  if present(s.title) {
    block(above: 8pt, below: 4pt, sticky: true, text(weight: "bold", s.title))
  }
  if s.empty {
    note("Операцій за період немає.")
  } else {
    data-table(s.table)
  }
}

#keep({
  v(8pt)
  for line in d.closing {
    block(above: 4pt, below: 4pt, line)
  }
  v(6pt)
  signatures(d.signatures, columns: 2)
})
