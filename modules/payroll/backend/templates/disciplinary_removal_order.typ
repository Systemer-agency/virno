// disciplinary_removal_order — «Наказ про зняття дисциплінарного стягнення»,
// document `disciplinary_removal`. No standard form: ст. 9 Закону № 996-XIV, ДСТУ 4163:2020;
// «(перевірити)». The employee, the action removed, the basis (ч. 2 ст. 151 КЗпП).
// Data: mod_payroll::forms::personnel::f5::DisciplinaryRemovalOrder. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, ())
#hr-title("НАКАЗ", "про дострокове зняття дисциплінарного стягнення", d.number, d.date, subtitle: d.subtitle)

#par[*Зняти* дисциплінарне стягнення (#d.action) з працівника:]
#employee-lines(d.employee, department: d.division)
#note(d.law)
#labeled([Підстава], d.basis, caption: "клопотання керівника підрозділу, профспілки")

#order-signs(d.head)
#v(4mm)
#signatures(d.signatures, columns: 2)
