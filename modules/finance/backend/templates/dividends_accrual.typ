// dividends_statement — «Розрахунок нарахування дивідендів» of the document dividends_accrual:
// the decision of the participants and the statement by participant (the dividends, the ПДФО and
// the military levy withheld at the accrual, пп. 170.5.4 ПКУ; the amount to pay); the requisites
// of ст. 9 Закону № 996-XIV.
// Data: mod_finance::documents::dividends_accrual::print::dividends_statement. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("Відомість нарахування дивідендів")
#data-table(d.rows)

#if d.entries.len() > 0 {
  section("Бухгалтерські проводки")
  for e in d.entries [#e \ ]
}

#keep({
  amount-words(d.words, label: "Нараховано дивідендів")
  note(d.note)
  signatures(d.signatures, columns: 2)
})
