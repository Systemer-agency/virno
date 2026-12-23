// production_report — «Звіт виробництва за зміну (накладна на передачу продукції на склад)»
// (production_output). Data: mod_production::forms::ProductionReportForm. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#if d.products != none {
  section("Продукція, передана на склад")
  data-table(d.products)
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  if d.words != none {
    amount-words(d.words, label: "Усього на суму", vat: "без ПДВ")
  }
}
#if d.services != none {
  section("Виконані роботи, надані послуги")
  data-table(d.services)
}
#if d.materials != none {
  section("Списано матеріалів за нормами")
  data-table(d.materials)
}
#if d.waste != none {
  section("Зворотні відходи")
  data-table(d.waste)
}

#keep({
  note(d.note)
  signatures(d.signatures, columns: 3)
})
