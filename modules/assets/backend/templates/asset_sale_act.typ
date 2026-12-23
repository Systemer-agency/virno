// asset_sale_act — «Акт приймання-передачі основних засобів» to the buyer
// (asset_disposal with the kind «Продаж»).
// Data: mod_assets::forms::AssetSaleAct. Blocks: /lib.typ, /assets.typ.
#import "/assets.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, number: d.number, date: d.date)

#parties(("Продавець", d.seller), ("Покупець", d.buyer))
#info(("Договір", d.contract), ("Підстава", d.reason))
#para(d.intro)

#data-table(d.lines)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  [Усього об'єктів: #d.count]
  amount-words(d.words, vat: d.vatWords)
  para(d.statement)
  if present(d.comment) { info(("Коментар", d.comment)) }
  signatures(d.signatures, columns: 2)
  note(d.footnote)
})
