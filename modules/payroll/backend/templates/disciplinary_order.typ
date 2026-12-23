// disciplinary_order — «Наказ про застосування дисциплінарного стягнення»,
// document `disciplinary_action`. No standard form: requisites of ст. 9 Закону № 996-XIV,
// ДСТУ 4163:2020; «(перевірити)». The employee, the misconduct with its dates, the kind of the
// action (ст. 147 КЗпП), the explanation or the act of refusal (ч. 1 ст. 149), the head and the
// acknowledgement against signature (ст. 149).
// Data: mod_payroll::forms::personnel::f5::DisciplinaryOrder. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, ())
#hr-title("НАКАЗ", d.subject, d.number, d.date, subtitle: d.subtitle)

#labeled([Проступок], d.violation, caption: "порушення трудової дисципліни")
#grid(
  columns: (1fr, 1fr),
  column-gutter: 6mm,
  labeled([Вчинено], d.violationDate),
  labeled([Виявлено], d.discoveryDate),
)
#v(2mm)
#par[*#d.verb*]
#employee-lines(d.employee, department: d.division)
#if present(d.explanation) { labeled([Пояснення], d.explanation, caption: "ч. 1 ст. 149 КЗпП") }
#if present(d.union) { labeled([Згода профспілки], d.union, caption: "ст. 43 КЗпП") }
#note(d.law)
#labeled([Підстава], d.basis, caption: "доповідна записка, акт, пояснення працівника")

#order-signs(d.head)
#v(4mm)
#signatures(d.signatures, columns: 2)
