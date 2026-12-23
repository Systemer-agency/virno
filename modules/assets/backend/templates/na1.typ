// na1 — «Акт введення в господарський оборот об'єкта права інтелектуальної власності у складі
// нематеріальних активів», типова форма № НА-1 (наказ Міністерства фінансів України від
// 22.11.2004 № 732), asset_commissioning of intangible assets. One act per object, each from a new page.
// Data: mod_assets::forms::Na1. Blocks: /lib.typ, /assets.typ.
#import "/assets.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#for (i, a) in d.acts.enumerate() {
  if i > 0 { pagebreak() }
  form-ref(d.formRef)
  act-header(d.org, d.approve)
  act-title(a.number, d.date, d.what)

  info(..d.info.map(i => (i.at(0), i.at(1))))
  para(d.intro)

  data-table(a.objects)
  kv-table(a.terms.map(r => (r.at(0), r.at(1))))

  keep({
    totals(..a.totals.map(t => (t.at(0), t.at(1))))
    amount-words(a.words, label: "Первісна вартість")
  })

  keep({
    para(d.conclusion)
    if present(d.comment) { info(("Примітка", d.comment)) }
    signatures(d.commission, columns: 2)
    signatures(d.accepted, columns: 2)
    section(d.accountingNote)
    signatures(d.chiefAccountant, columns: 2)
  })
}
