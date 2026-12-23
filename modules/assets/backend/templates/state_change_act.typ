// state_change_act — «Акт про зміну стану необоротних активів» (переведення на реконструкцію,
// модернізацію, консервацію, повернення в експлуатацію), asset_state_change. Типової форми немає:
// реквізити ст. 9 Закону № 996-XIV, за зразком BAS «Зміна стану ОЗ».
// Data: mod_assets::documents::asset_state_change::print::state_change_act. Blocks: /lib.typ, /assets.typ.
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
