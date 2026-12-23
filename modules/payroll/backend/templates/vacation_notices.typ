// vacation_notices — «Повідомлення про час початку щорічної відпустки» (ст. 10 Закону «Про
// відпустки»: not later than two weeks before the start set by the schedule), document
// `vacation_schedule`: one page per row of the schedule with a place for the signature of the
// employee. A free form, marked «(перевірити)».
// Data: mod_payroll::forms::personnel::VacationNotices. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#for (i, x) in d.notices.enumerate() {
  if i > 0 { pagebreak() }
  official-head(d.org, ())
  hr-title("ПОВІДОМЛЕННЯ", "про час початку щорічної відпустки", x.n, x.date, subtitle: d.subtitle)
  grid(
    columns: (1fr, 30mm),
    column-gutter: 6mm,
    on-line(text(weight: "bold", x.name), "прізвище, ім'я, по батькові працівника"),
    on-line(x.tabNumber, "табельний номер"),
  )
  on-line(x.division, "назва структурного підрозділу")
  on-line(x.position, "посада (професія)")
  v(4mm)
  par(justify: true, x.text)
  v(2mm)
  note("Про дату початку відпустки працівника повідомляють письмово не пізніше ніж за два тижні до встановленого графіком терміну (ст. 10 Закону України «Про відпустки»). Повідомити до: " + x.notifyBy + ".")
  head-sign(d.head)
  v(4mm)
  signatures((d.officer, d.executor), columns: 2)
  ack-line([З повідомленням\ ознайомлений(а)])
}
#if d.notices.len() == 0 { note("У графіку немає рядків.") }
