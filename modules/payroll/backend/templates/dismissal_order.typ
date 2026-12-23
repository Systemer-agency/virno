// dismissal_order — «Наказ (розпорядження) про припинення трудового договору (контракту)»,
// типова форма № П-4 (наказ Держкомстату України від 05.12.2008 № 489), with the calculation
// of the compensation of unused vacation (ст. 83 КЗпП; Order 100 average) and of the severance
// pay (ст. 44 КЗпП) in separate sections, then the totals of the document. Document
// `dismissal`. Data: mod_payroll::forms::DismissalOrder. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, d.formRef)
#order-title("про припинення трудового договору (контракту)", d.number, d.date)

#labeled([*Звільнити*], d.dismissalDate, caption: "дата звільнення (останній день роботи)")
#v(2mm)
#employee-lines(d.employee)
#labeled([Причина та підстава звільнення], d.reason, caption: "згідно із законодавством, з посиланням на статтю (пункт) КЗпП України")
#labeled([Компенсація], d.compensation)
#labeled([Утримати], "", caption: "за дні використаної авансом відпустки (кількість днів)")
#labeled([Вихідна допомога], d.severance, caption: "у розмірі (грн), у випадках, передбачених статтею 44 КЗпП України")
#labeled([Підстава], d.basis, caption: "заява працівника, службова записка тощо")

#order-signs(d.head)

#if d.calc != none {
  let c = d.calc
  if c.compensation != none {
    let k = c.compensation
    calc-title("Розрахунок компенсації за невикористану відпустку")
    if present(k.recomputed) { note(k.recomputed) }
    if present(k.basePeriod) {
      info(("Розрахунковий період", k.basePeriod))
    }
    if k.months != none { data-table(k.months) }
    if present(k.text) { note(k.text) }
    keep({
      calc-lines(k.lines)
      calc-lines(k.result)
      if present(k.norms) { note(k.norms) }
    })
  }
  if c.severance != none {
    let v = c.severance
    calc-title("Розрахунок вихідної допомоги (ст. 44 КЗпП України)")
    if present(v.basePeriod) {
      info(("Розрахунковий період", v.basePeriod))
    }
    if v.months != none { data-table(v.months) }
    if present(v.text) { note(v.text) }
    keep({
      calc-lines(v.lines)
      if present(v.norms) { note(v.norms) }
    })
  }
  keep({
    v(2mm)
    calc-lines(c.totals)
    calc-signs(c.signatures)
  })
}
