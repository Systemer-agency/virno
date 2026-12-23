// aux_service_report — «Звіт допоміжного виробництва» про надані послуги (aux_service_report).
// Data: mod_production::forms::AuxServiceReportPrint. Blocks: /lib.typ.
// A free form with the requisites of ст. 9 ч. 2 Закону № 996-XIV.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Усього надано послуг на суму", vat: "без ПДВ (за плановою собівартістю)")
  note(d.note)
  section("Здав")
  signatures(d.handed, columns: 2)
  section("Прийняли")
  signatures(d.accepted, columns: 2)
  section("Перевірив")
  signatures(d.checked, columns: 2)
})
