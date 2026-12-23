// vat_correction — «Уточнюючий розрахунок податкових зобов'язань з податку на додану вартість у
// зв'язку з виправленням самостійно виявлених помилок» (document vat_correction).
// Form: наказ Міністерства фінансів України від 28.01.2016 № 21 у ред. наказу від 09.08.2024
// № 400 (графи 1–6, розд. VI Порядку заповнення). Data: mod_vat::forms::VatCorrectionForm.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#form-ref(d.formRef)
#align(center, block(above: 6pt, below: 6pt, text(size: 12pt, weight: "bold", d.title)))
#info(..d.head)

#section("Показники декларації")
#data-table(d.lines)

#info(..d.summary)

#keep({
  signatures(d.signatures, columns: 2)
  note(d.note)
})
