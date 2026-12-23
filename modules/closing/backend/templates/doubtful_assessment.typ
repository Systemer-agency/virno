// doubtful_debt_assessment_act — «Акт оцінки сумнівної дебіторської заборгованості» of the
// document doubtful_debt_assessment (П(С)БО 10 п. 8, метод абсолютної суми).
// Data: mod_closing::forms::DoubtfulAssessmentAct. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("Дебітори і сумнівна заборгованість")
#data-table(d.debts)

#keep({
  amount-words(d.words, label: "Разом сумнівна заборгованість")
  note(d.note)
  signatures(d.signatures, columns: 2)
})
