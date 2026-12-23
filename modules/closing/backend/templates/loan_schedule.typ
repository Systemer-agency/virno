// loan_schedule_print — «Графік погашення довгострокової заборгованості» of the document
// loan_schedule (Інструкція 291, субрахунок 611).
// Data: mod_closing::forms::LoanSchedulePrint. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("Платежі")
#data-table(d.payments)

#keep({
  amount-words(d.words, label: "Разом до погашення")
  note(d.note)
  signatures(d.signatures, columns: 2)
})
