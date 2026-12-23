// oz3 — «Акт на списання основних засобів», типова форма № ОЗ-3
// (за зразком типової; наказ Мінстату № 352 не чинний, наказ № 266), asset_disposal with the kind «Ліквідація».
// Data: mod_assets::forms::Oz3. Blocks: /lib.typ, /assets.typ.
#import "/assets.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#form-ref(d.formRef)
#act-header(d.org, d.approve)
#act-title(d.number, d.date, d.what)

#info(..d.info.map(i => (i.at(0), i.at(1))))
#para(d.intro)

#data-table(d.objects)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [Кількість об'єктів: #d.count]
  note(d.monthNote)
  amount-words(d.words, label: "Залишкова вартість, що списується")
  para(d.conclusion)
  para(d.vatBasis)
  if present(d.comment) { info(("Примітка", d.comment)) }
})

#keep({
  section(d.resultsTitle)
  blank-table(d.resultsHeader, ("1fr", "16mm", "18mm", "22mm", "24mm", "24mm"), 3)
  para(d.resultsNote)
})

#keep({
  signatures(d.commission, columns: 2)
  signatures(d.responsible, columns: 2)
  section(d.accountingNote)
  signatures(d.accounting, columns: 2)
})
