// oz2 — «Акт приймання-здавання відремонтованих, реконструйованих та модернізованих об'єктів»,
// форма № ОЗ-2 за зразком типової (наказ Мінстату № 352 не чинний, наказ № 266), asset_improvement.
// Data: mod_assets::forms::Oz2. Blocks: /lib.typ, /assets.typ.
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
  amount-words(d.words, label: "Вартість робіт")
})

#section(d.changesTitle)
#blank-table(("Показник", "До робіт", "Після робіт"), ("1fr", "45mm", "45mm"), 3)

#keep({
  para(d.conclusion)
  if present(d.comment) { info(("Примітка", d.comment)) }
  signatures(d.commission, columns: 2)
  signatures(d.handover, columns: 2)
  section(d.accountingNote)
  signatures(d.chiefAccountant, columns: 2)
})
