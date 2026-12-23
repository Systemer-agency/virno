// vacation_schedule_print — «Графік відпусток», document `vacation_schedule`,
// landscape. The model form (додаток 41 до наказу Мін'юсту № 1860/5) is not
// mandatory; its columns 1–6 are all here. The head approves the schedule, the trade union agrees
// it («ПОГОДЖУЮ», a signature line); columns for the actual dates, the transfer and the notice are
// filled in during the year.
// Data: mod_payroll::forms::personnel::VacationSchedulePrint. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#act-header(d.org, d.approve)
#hr-title("ГРАФІК ВІДПУСТОК", d.year, d.number, d.date, subtitle: d.subtitle)
#if present(d.division) { info(("Структурний підрозділ", d.division)) }
#v(1mm)
#data-table(d.table)
#signatures(d.signatures, columns: 2)
