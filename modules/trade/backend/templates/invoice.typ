// invoice — «Рахунок на оплату» / Invoice (customer_invoice, sales_invoice), in Ukrainian,
// English or both.
// Data: mod_trade::documents::customer_invoice::print::invoice. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

// Payment requisites of the supplier: what the buyer copies into its payment order.
#block(width: 100%, stroke: rule-stroke, inset: 6pt, below: 4pt, {
  set text(size: base-size)
  text(weight: "bold", d.payment.title)
  v(2pt)
  grid(
    columns: (width-of(d.payment.at("labelWidth", default: "38mm")), 1fr),
    column-gutter: 3mm,
    row-gutter: 3pt,
    ..d.payment.rows.filter(r => present(r.at(1))).map(r => (
      [#r.at(0):],
      if r.at(2) { text(weight: "bold", r.at(1)) } else { r.at(1) },
    )).flatten(),
  )
})

#doc-titles(d.titles)

#parties(..d.parties.map(p => (p.at(0), p.at(1))))
#info(..d.info.map(i => (i.at(0), i.at(1))))

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [#d.countLabel: #d.count]
  amount-words(d.words, label: d.wordsLabel, vat: d.vatWords)
  if present(d.comment) { info((d.commentLabel, d.comment)) }
  let terms = if type(d.terms) == str { (d.terms,) } else { d.terms }
  if terms.len() == 2 {
    grid(columns: (1fr, 1fr), column-gutter: 6mm, note(terms.at(0)), note(terms.at(1)))
  } else { note(terms.at(0)) }
  signatures(d.signatures, columns: 2)
})
