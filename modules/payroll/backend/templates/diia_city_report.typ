// diia_city_report — «Дані для звіту про відповідність резидента Дія Сіті» (report
// diia_city_annual). Закон № 1667-IX ст. 13 ч. 2–4; форма — додаток до Порядку, затвердженого
// постановою КМУ від 30.12.2022 № 1492 (у ред. № 973): твердження про середню місячну винагороду
// і середньооблікову кількість за кожен місяць, частка кваліфікованого доходу.
// Data: mod_payroll::payroll::reports::diia_city_annual::print. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, subtitle: d.subtitle)
#info(..d.info.map(i => (i.at(0), i.at(1))))
#if d.at("empty", default: false) {
  v(6pt)
  note(d.note)
} else {
  section(d.pay_title)
  data-table(d.pay)
  section(d.headcount_title)
  data-table(d.headcount)
  section(d.share_title)
  data-table(d.share)
  info(..d.share_info.map(i => (i.at(0), i.at(1))))
  keep({
    v(6pt)
    note(d.note)
    signatures(d.signatures, columns: 2)
  })
}
