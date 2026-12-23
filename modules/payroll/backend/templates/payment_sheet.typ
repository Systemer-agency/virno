// payment_sheet — «Платіжна відомість» of a salary payment (document `salary_payment`): cash
// desk — with the column «Підпис про одержання», bank transfer to the employees' accounts —
// with the РНОКПП and IBAN of every employee and the signature of the head. Data: mod_payroll::forms::PaymentSheet. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#if d.cash {
  // approval of the cash payment by the head and the chief accountant
  align(right, block(width: 110mm, {
    set text(size: 8.5pt)
    [До каси для оплати в строк з «\_\_\_\_» по «\_\_\_\_» \_\_\_\_\_\_\_\_\_\_ 20\_\_\_ р.]
    linebreak()
    [у сумі: *#d.words*]
    v(2mm)
    for s in d.approval { sign-block(s); v(2pt) }
  }))
}
#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)
#info(
  (if d.cash { "Каса" } else { "Рахунок підприємства" }, d.holder),
  ("Реквізити рахунку", d.holderLine),
  ("Підстава", d.basedOn),
)

#data-table(d.lines)

#keep({
  totals(("Усього за відомістю", d.total))
  [Кількість працівників: #d.count]
  amount-words(d.words, label: "Сума словами")
  if d.cash {
    block(above: 6pt, below: 4pt)[За цією відомістю виплачено \_\_\_\_\_\_\_\_\_\_\_\_\_\_ грн, депоновано \_\_\_\_\_\_\_\_\_\_\_\_\_\_ грн.]
  }
  if present(d.comment) { info(("Коментар", d.comment)) }
  signatures(d.signatures, columns: 2)
})
