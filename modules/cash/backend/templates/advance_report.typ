// advance_report — «Звіт про використання коштів / електронних грошей, виданих на відрядження
// або під звіт» (advance_report), both sides on two pages.
// Form: наказ Мінфіну від 28.09.2015 № 841 (у редакції наказу Мінфіну від 09.05.2023 № 239);
// a report before 13.07.2023 — the words of the earlier redaction (`funds`).
// Data: mod_cash::forms::AdvanceReportForm. Blocks: /lib.typ, /cash.typ.
#import "/lib.typ": *
#import "/cash.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)
#set text(size: 8.5pt)

#let cap(t) = sig-caption(t)
#let sup(n) = super(str(n))

#form-ref(d.formRef)
// a report dated before 06.11.2015: another form was in force, the program has not got it
#if present(d.at("notice", default: none)) {
  block(width: 100%, above: 4pt, below: 4pt, text(size: 8pt, style: "italic", d.notice))
}

#align(center, block(above: 8pt, below: 8pt, {
  text(size: 11pt, weight: "bold", d.title)
  linebreak()
  text(size: 11pt, weight: "bold")[№ #d.number від #d.date]
}))

#grid(
  columns: (1fr, 68mm),
  column-gutter: 10mm,
  {
    [Найменування податкового агента]
    fill-line(d.orgName, caption: "(повне найменування юридичної особи чи прізвище, ім'я та по батькові (за наявності) самозайнятої особи)")
    code-box(d.orgCode)
    linebreak()
    cap[податковий номер#sup(1) або серія (за наявності) та номер паспорта платника податків#sup(2)]
    v(6pt)
    [Фізична особа — платник податків (підзвітна особа)]
    fill-line(d.person, caption: "(прізвище, ім'я, по батькові (за наявності))")
    code-box(d.personCode)
    linebreak()
    cap[реєстраційний номер облікової картки платника податків - фізичної особи або серія (за наявності) та номер паспорта платника податків#sup(2)]
  },
  {
    [Звіт затверджено в сумі:]
    v(2pt)
    fill-line(text(weight: "bold", d.approved), align-value: center)
    fill-line(d.approvedWords, caption: "(словами)")
    v(4pt)
    [Керівник (уповноважена особа) / самозайнята особа]
    fill-line(if present(d.director) { [#h(1fr)#d.director] }, caption: "(підпис)")
    [«\_\_\_» \_\_\_\_\_\_\_\_\_\_\_\_ 20\_\_ року]
  },
)

#v(4pt)
#labeled("Призначення авансу", d.purpose)
#if present(d.position) { labeled("Посада підзвітної особи", d.position) }

#let amounts = {
  let rows = (
    ("Залишок попереднього авансу", d.previous),
    ("Перевитрата", d.previousOverspent),
    ("Одержано (від кого, № та дата)", ""),
  )
  for (i, r) in d.received.enumerate() {
    rows.push((str(i + 1) + ". " + r.at(0), r.at(1)))
  }
  let total-row = rows.len()
  rows.push(("Усього отримано", d.receivedTotal))
  rows.push(("Витрачено", d.spent))
  rows.push(("Залишок", d.remainder))
  rows.push(("Перевитрата", d.overspent))
  line-table(
    widths: (1fr, 26mm),
    header: ("", "Сума (грн, коп.)"),
    aligns: (left, right),
    rows: rows,
    bold-rows: (total-row,),
    size: 8pt,
  )
}

#let entries = {
  let rows = d.entries
  while rows.len() < 4 { rows.push(("", "", "")) }
  line-table(
    widths: (1fr, 1fr, 26mm),
    header: ("Дебет", "Кредит", "Сума (грн, коп.)"),
    aligns: (center, center, right),
    rows: rows,
    size: 8pt,
  )
}

#grid(columns: (1fr, 62mm), column-gutter: 6mm, amounts, entries)

#v(4pt)
#grid(
  columns: (auto, 22mm, 1fr),
  column-gutter: 2mm,
  align: (left + top, left + top, left + top),
  [Додаток:],
  fill-line(d.attachments, align-value: center),
  [(перелік документів наведено на зворотному боці цього Звіту)],
)

#let settle-label = if d.settle.kind == "overspent" { "Перевитрата видана" } else if present(d.settle.amount) { "Залишок унесений" } else { "Залишок унесений / Перевитрата видана" }
#let settle-doc = if present(d.settle.document) { d.settle.document } else { "касовий ордер / платіжна інструкція" }
#grid(
  columns: (auto, auto, 24mm, auto, auto, auto, 24mm, auto, 26mm),
  column-gutter: 1.5mm,
  align: left + top,
  settle-label, [в сумі], fill-line(text(weight: "bold", d.settle.amount), align-value: center), [грн, коп.],
  settle-doc, [№], fill-line(d.settle.number, align-value: center), [від],
  fill-line(d.settle.date, caption: "(дата документа)", align-value: center),
)

#block(above: 6pt, below: 4pt)[При неповерненні суми надміру витрачених #d.at("funds", default: "коштів / електронних грошей") протягом звітного місяця, на який припадає граничний строк повернення:]
#text(weight: "bold")[Сума податку \_\_\_\_\_\_\_ (грн, коп.) = неповернута сума#sup(3) \_\_\_\_\_\_\_\_ (грн, коп.) х ставка податку#sup(4) \_\_\_\_\_\_ : 100]

#v(8pt)
#let person-sign(label, name) = grid(
  columns: (62mm, 1fr, 1fr),
  column-gutter: 6mm,
  align: (left + top, center + top, center + top),
  text(weight: "bold", label),
  fill-line(none, caption: "(підпис)"),
  fill-line(name, caption: "(прізвище, ім'я, по батькові (за наявності))", align-value: center),
)
#keep({
  person-sign("Головний бухгалтер (особа, відповідальна за ведення бухгалтерського обліку) / самозайнята особа", d.accountant)
  v(4pt)
  text(weight: "bold", "З розрахунком ознайомлений:")
  person-sign("Фізична особа — платник податків (підзвітна особа)", d.person)
})

#v(6pt)
#block(text(size: small-size, {
  for (i, f) in d.footnotes.enumerate() {
    [#super(str(i + 1)) #f]
    linebreak()
  }
}))

#pagebreak()
#align(right, text(weight: "bold", "Зворотний бік"))
#v(4pt)
#line-table(
  widths: (11mm, 22mm, 1fr, 26mm, 20mm),
  header: ("№ з/п", "Дата документа", "Кому, за що і на підставі якого документа понесено витрати", "Сума (грн, коп.)", "Дебет рахунка"),
  aligns: (center, center, left, right, center),
  rows: d.lines + (("", "", "Усього", d.total, ""),),
  bold-rows: (d.lines.len(),),
  numbers: true,
)
#v(10pt)
#keep({
  // the back side of the blank (наказ Мінфіну № 841): the signature alone, no name line
  grid(
    columns: (62mm, 1fr),
    column-gutter: 6mm,
    align: (left + top, center + top),
    text(weight: "bold", "Фізична особа — платник податків (підзвітна особа)"),
    fill-line(none, caption: "(підпис)"),
  )
  [«\_\_\_» \_\_\_\_\_\_\_\_\_\_\_\_ 20\_\_ року]
})
