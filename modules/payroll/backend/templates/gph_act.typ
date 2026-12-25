// gph_act — «Акт приймання-передачі виконаних робіт (наданих послуг)» за цивільно-правовим
// договором (ЦПХ). State form is not established; the requisites follow ст. 9 Закону «Про
// бухгалтерський облік та фінансову звітність в Україні» № 996-XIV and ст. 882 ЦКУ (the
// customer accepts the work by an act): the title, number and date, the parties with their
// codes, the contract, the period, the works with measures, the total in figures and words,
// the withholdings (довідково: ПДФО, військовий збір, ЄСВ), signatures of both parties.
// The same form prints the act under a gig contract of a Дія Сіті resident (Закон
// № 1667-IX): the title, the subtitle and the labels of the parties come from the data.
// Data: mod_payroll::forms::orders::GphActForm. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)
#parties((d.customerLabel, d.customer), (d.contractorLabel, d.contractor))
#info(("Договір", d.contract), ("Період виконання робіт", d.period), ("Місце складання", d.place))
#if d.works != none [
  #par[Виконавець виконав, а Замовник прийняв такі роботи (послуги):]
  #data-table(d.works)
  #amount-words(d.words, label: "Загальна вартість виконаних робіт (наданих послуг)")
  #par[Роботи (послуги) виконано повністю, у строк і належної якості. Сторони претензій одна до одної не мають.]
]
// the annual break of a gig specialist paid apart from the fee (Закон № 1667-IX, ч. 4–7 ст. 21)
#if d.breaks != none [
  #par[Згідно з гіг-контрактом (ч. 7 ст. 21 Закону № 1667-IX) окремо від винагороди оплачується щорічна перерва:]
  #data-table(d.breaks)
  #amount-words(d.breakWords, label: "Оплата щорічної перерви")
]
#section("Утримання з винагороди (довідково)")
#calc-lines(d.withholdings)
#note(d.withholdingsNote)
#keep({
  v(6mm)
  signatures(d.signatures, columns: 2)
})
