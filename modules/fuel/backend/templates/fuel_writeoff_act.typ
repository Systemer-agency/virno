// fuel_writeoff_act — «Акт списання паливно-мастильних матеріалів» (зведений первинний документ
// за подорожніми листами періоду, ст. 9 Закону № 996-XIV). Data: mod_fuel::forms::WriteoffActForm.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#act-header(d.org, d.approve)
#doc-title(d.title, number: d.number, date: d.date, subtitle: "за період " + d.period)

#info(
  ("Транспортний засіб", d.vehicle),
  ("Комісія", d.commission),
)

#block(above: 4pt, below: 6pt, d.opening)

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Усього списано на суму", vat: "без ПДВ (за собівартістю)")
  if present(d.comment) { info(("Висновок комісії", d.comment)) }
  signatures(d.signatures, columns: 3)
})
