// capital_withdrawal_certificate — «Довідка-розрахунок податку на виведений капітал» of the
// document capital_withdrawal (резидент Дія Сіті на особливих умовах, п. 135.2 ПКУ).
// Data: mod_closing::forms::CapitalWithdrawalCertificate. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("Розрахунок податку")
#data-table(d.calc)

#if d.entries.len() > 0 {
  section("Бухгалтерська проводка")
  for e in d.entries [#e \ ]
}

#keep({
  amount-words(d.words, label: "Податок на виведений капітал")
  note(d.note)
  signatures(d.signatures, columns: 2)
})
