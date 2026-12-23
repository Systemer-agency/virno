// sick_leave_calc — «Розрахунок допомоги по тимчасовій непрацездатності» (document
// `sick_leave`): the average by Порядок № 1266 (постанова КМУ від 26.09.2001 № 1266) and the
// payments by the employer and the Pension Fund of Ukraine (Закон № 1105-XIV, абз. 2 ч. 2 ст. 15, ст. 17).
// Data: mod_payroll::forms::SickLeaveCalc. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#align(center, block(above: 6pt, below: 10pt, {
  text(size: 13pt, weight: "bold", d.title)
  linebreak()
  text(size: 11pt, weight: "bold", d.subtitle)
}))
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("1. Середня заробітна плата (Порядок № 1266)")
#let a = d.average
#if present(a.recomputed) { note(a.recomputed) }
#if present(a.basePeriod) { info(("Розрахунковий період", a.basePeriod)) }
#if a.months != none { data-table(a.months) }
#if present(a.text) { note(a.text) }
#calc-lines(a.lines)
#if present(a.norms) { note(a.norms) }

#section("2. Нарахування допомоги")
#data-table(d.payments)
#keep({
  totals(
    ("Допомога за листком, усього", d.total),
    ("у т. ч. коштом роботодавця (перші 5 днів)", d.employerTotal),
    ("у т. ч. коштом ПФУ (до заяви-розрахунку)", d.pfuTotal),
  )
  if present(d.words) { amount-words(d.words, label: "Допомога за листком (словами)") }
  note(d.taxNote)
  if present(d.pfuWarnings) { note(d.pfuWarnings) }
  if present(d.payNorms) { note(d.payNorms) }
  calc-signs(d.signatures)
})
