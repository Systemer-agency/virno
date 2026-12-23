// finance_schedule_print — «Графік платежів за договором» of the document finance_schedule
// (requisites of ст. 9 Закону № 996-XIV).
// Data: mod_finance::forms::SchedulePrint. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("Платежі")
#data-table(d.rows)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Разом основної суми до погашення")
  note(d.note)
  signatures(d.signatures, columns: 2)
})
