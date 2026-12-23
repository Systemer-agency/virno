// valuation_calc — «Розрахунок оцінки необоротних активів, утримуваних для продажу» (бухгалтерська
// довідка, НП(С)БО 27 розд. II п. 9–11), asset_held_for_sale_valuation. Типової форми немає:
// реквізити ст. 9 Закону № 996-XIV.
// Data: mod_assets::documents::asset_held_for_sale_valuation::print::valuation_calc. Blocks: /lib.typ, /assets.typ.
#import "/assets.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#act-header(d.org, d.approve)
#act-title(d.number, d.date, d.what)

#info(..d.info.map(i => (i.at(0), i.at(1))))
#para(d.intro)

#data-table(d.objects)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  para(d.conclusion)
  if present(d.comment) { info(("Примітка", d.comment)) }
  signatures(d.signers, columns: 2)
})
