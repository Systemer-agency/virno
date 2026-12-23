// template_custody_act — «Акт приймання-передачі цінностей на відповідальне зберігання» (and «Акт
// повернення цінностей з відповідального зберігання») of the document template_operation: a
// primary document in a free form with the requisites of ст. 9 ч. 2 Закону № 996-XIV.
// Data: mod_template::documents::template_operation::print::template_custody_act.
// Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#parties(("Зберігач", d.org), ("Поклажодавець", d.owner))
#info(..d.info.map(i => (i.at(0), i.at(1))))
#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Вартість цінностей за актом")
  note(d.note)
  signatures(d.signatures, columns: 2)
})
