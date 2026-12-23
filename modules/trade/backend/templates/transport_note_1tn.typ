// transport_note_1tn — «Товарно-транспортна накладна» (форма № 1-ТН, додаток 7 до Правил
// перевезень вантажів автомобільним транспортом, наказ Мінтрансу № 363), три примірники
// (п. 11.3). Data: mod_trade::documents::transport_note::print::transport_note_1tn.
// Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#for (i, copy) in d.copies.enumerate() {
  if i > 0 { pagebreak() }
  align(right, text(size: small-size, copy))
  doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)
  info(..d.place.map(r => (r.at(0), r.at(1))))
  parties(..d.parties.map(p => (p.at(0), p.at(1))))
  info(..d.transport.map(r => (r.at(0), r.at(1))))
  section("Відомості про вантаж")
  data-table(d.lines)
  keep({
    totals(..d.totals.map(t => (t.at(0), t.at(1))))
    amount-words(d.words, label: "Усього відпущено на суму", vat: d.vatWords)
    info(..d.cargo.map(r => (r.at(0), r.at(1))))
    if present(d.comment) { info(("Коментар", d.comment)) }
    signatures(d.signatures, columns: 2)
  })
}
