// vat_complaint — «Заява про допущення продавцем товарів / послуг помилок при зазначенні
// обов'язкових реквізитів податкової накладної та/або порушення продавцем / покупцем граничних
// термінів реєстрації в ЄРПН податкової накладної та/або розрахунку коригування (Д6)»: додаток 6
// до декларації з ПДВ (наказ МФУ № 21 у ред. наказу № 400; електронна форма J0215826),
// п. 201.10 ПКУ. Data: mod_vat::vat_return::complaint::print::ComplaintForm.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#form-ref(d.formRef)
#align(center, block(above: 6pt, below: 6pt, text(size: 12pt, weight: "bold", d.title)))
#info(..d.head)
#block(above: 6pt, below: 6pt, text(d.statement))

#data-table(d.rows)

#info(..d.summary)

#keep({
  signatures(d.signatures, columns: 2)
  note(d.note)
})
