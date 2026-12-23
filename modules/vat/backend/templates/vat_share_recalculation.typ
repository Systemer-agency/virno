// vat_share_recalculation — «Річний перерахунок частки ПДВ (п. 199.4 ПКУ)»: бухгалтерська довідка
// (первинний документ, ст. 9 Закону № 996-XIV: назва, дата, підприємство, зміст і обсяг операції,
// посади й підписи відповідальних осіб) з розрахунком частки за т. 1 і т. 2 додатка 5 (Д5,
// J0215726) до декларації з ПДВ (наказ МФУ № 21 у ред. наказу № 400).
// Data: mod_vat::vat_return::share_recalc::print::ShareRecalculationForm.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#align(center, block(above: 6pt, below: 6pt, text(size: 12pt, weight: "bold", d.title)))
#info(..d.head)

#section("Розрахунок частки за рік (таблиця 1 додатка 5)")
#info(..d.share)

#section("Перерахунок податкових зобов'язань за п. 198.5, 199.1 ПКУ (таблиця 2 додатка 5)")
#data-table(d.rows)

#info(..d.summary)

#keep({
  signatures(d.signatures, columns: 2)
  note(d.note)
})
