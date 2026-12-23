// oz1 — «Акт приймання-передачі (внутрішнього переміщення) основних засобів»,
// форма № ОЗ-1 за зразком типової (наказ Мінстату № 352 не чинний, наказ № 266), asset_commissioning.
// One act per object (or group of identical objects of the same value), each from a new page.
// Data: mod_assets::forms::Oz1. Blocks: /lib.typ, /assets.typ.
#import "/assets.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#for (i, a) in d.acts.enumerate() {
  if i > 0 { pagebreak() }
  form-ref(d.formRef)
  act-header(d.org, d.approve)
  act-title(a.number, d.date, d.what)

  info(..a.info.map(i => (i.at(0), i.at(1))))
  para(a.intro)

  data-table(a.objects)

  keep({
    totals(..a.totals.map(t => (t.at(0), t.at(1))))
    [Кількість об'єктів: #a.count]
    amount-words(a.words, label: "Загальна первісна вартість")
  })

  if present(a.accounting) {
    section(a.accountingTitle)
    data-table(a.accounting)
  }
  if present(a.tax) {
    section(a.taxTitle)
    data-table(a.tax)
  }

  keep({
    para(a.conclusion)
    if present(d.comment) { info(("Примітка", d.comment)) }
    signatures(a.commission, columns: 2)
    signatures(a.handover, columns: 2)
    section(a.accountingNote)
    signatures(a.chiefAccountant, columns: 2)
  })
}
