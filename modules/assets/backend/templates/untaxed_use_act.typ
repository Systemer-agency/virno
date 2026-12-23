// untaxed_use_act — «Акт про початок використання необоротних активів у неоподатковуваних
// операціях» (п. 198.5 ПКУ), asset_untaxed_use. Типової форми немає: реквізити ст. 9 Закону
// № 996-XIV і база податкових зобов'язань за п. 198.5 ПКУ (п. 189.1 ПКУ).
// Data: mod_assets::documents::asset_untaxed_use::print::untaxed_use_act. Blocks: /lib.typ, /assets.typ.
#import "/assets.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#act-header(d.org, d.approve)
#act-title(d.number, d.date, d.what)

#info(..d.info.map(i => (i.at(0), i.at(1))))
#para(d.intro)

#data-table(d.objects)
[Кількість об'єктів: #d.count]

#keep({
  para(d.conclusion)
  if present(d.comment) { info(("Примітка", d.comment)) }
  signatures(d.commission, columns: 2)
  signatures(d.responsible, columns: 2)
  section(d.accountingNote)
  signatures(d.chiefAccountant, columns: 2)
})
