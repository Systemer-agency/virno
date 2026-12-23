// capital_withdrawal_return_certificate — «Довідка-розрахунок зменшення податку на виведений
// капітал» of the document capital_withdrawal_return (резидент Дія Сіті на особливих умовах,
// пп. 137.10.5 ПКУ).
// Data: mod_closing::forms::CapitalWithdrawalReturnCertificate. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("Розрахунок зменшення податку")
#data-table(d.calc)

#if d.entries.len() > 0 {
  section("Бухгалтерська проводка")
  for e in d.entries [#e \ ]
}

#keep({
  amount-words(d.words, label: "Зменшення податку на виведений капітал")
  note(d.note)
  signatures(d.signatures, columns: 2)
})
