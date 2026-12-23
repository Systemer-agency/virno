// na3 — «Акт вибуття (ліквідації) об'єкта права інтелектуальної власності у складі нематеріальних
// активів», типова форма № НА-3 (наказ Міністерства фінансів України від 22.11.2004 № 732, Порядок
// розд. 3 п. 3.1–3.4), asset_disposal (ліквідація) of intangible assets. One act per object, each from
// a new page.
// Data: mod_assets::documents::asset_disposal::print::na3. Blocks: /lib.typ, /assets.typ.
#import "/assets.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#for (i, a) in d.acts.enumerate() {
  if i > 0 { pagebreak() }
  form-ref(d.formRef)
  act-header(d.org, d.approve)
  act-title(a.number, d.date, d.what)

  para(d.intro)
  data-table(a.objects)
  kv-table(a.details.map(r => (r.at(0), r.at(1))))

  keep({
    amount-words(a.words, label: "Залишкова вартість")
    para(d.suitability)
    para(d.conclusion)
    if present(d.comment) { info(("Примітка", d.comment)) }
    signatures(d.commission, columns: 2)
    signatures(d.responsible, columns: 2)
    section(d.accountingNote)
    signatures(d.chiefAccountant, columns: 2)
  })
}
