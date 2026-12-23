// cash_book_sheet — «Вкладний аркуш касової книги» і «Звіт касира» (report cash_book).
// Typical form № КО-4: додаток 5 до Положення про ведення касових операцій у національній
// валюті в Україні (постанова Правління НБУ від 29.12.2017 № 148, пункт 39 розділу IV).
// One page per day with operations; each page has two parts with the same page number.
// Data: mod_cash::forms::CashBookSheet. Blocks: /lib.typ, /cash.typ.
#import "/lib.typ": *
#import "/cash.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

// The approval reference («Додаток 5 … (пункт 39 розділу IV)», «Типова форма № КО-4») at the
// top of every sheet, then the organization and the cash desk.
#let head = {
  official-ref(d.formRef, code: d.formCode)
  set text(size: small-size + 1pt)
  [#d.orgName, ідентифікаційний код за #d.orgCodeLabel #d.orgCode]
  linebreak()
  [Каса: #d.desk#if present(d.currency) [, валюта #d.currency]]
}

#let part(label, day) = block(breakable: true, width: 100%, {
  grid(
    columns: (1fr, auto, auto),
    column-gutter: 8mm,
    align: (left + bottom, left + bottom, right + bottom),
    text(size: 11pt, weight: "bold")[Каса за #day.date],
    text(size: 11pt)[Сторінка #day.page],
    text(size: small-size + 1pt, fill: caption-fill, upper(label)),
  )
  v(4pt)
  let rows = (("", "Залишок на початок дня", "", day.opening, "X"),)
  rows += day.rows
  let total = rows.len()
  rows += (
    ("", "Разом за день", "", day.receipt, day.expense),
    ("", "Залишок на кінець дня", "", day.closing, "X"),
    ("", "у тому числі на зарплату", "", "", "X"),
  )
  line-table(
    widths: (26mm, 1fr, 30mm, 27mm, 27mm),
    header: ("Номер документа", "Від кого отримано чи кому видано", "Номер кореспондуючого рахунку, субрахунку", d.receiptTitle, d.expenseTitle),
    aligns: (center, left, center, right, right),
    rows: rows,
    numbers: true,
    bold-rows: (0, total, total + 1),
  )
  v(6pt)
  keep({
    block(width: 55%, sign-line("Касир", d.cashier, caption: "(підпис, прізвище, ініціали)"))
    v(2pt)
    [Записи в касовій книзі перевірив і документи в кількості #day.receiptDocs прибуткових та #day.expenseDocs видаткових одержав.]
    v(4pt)
    block(width: 55%, sign-line("Бухгалтер", none, caption: "(підпис, прізвище, ініціали)"))
  })
})

#if d.days.len() == 0 {
  head
  align(center, block(above: 20pt, text(size: 11pt)[За період #d.period касових операцій у касі «#d.desk» не було.]))
} else {
  for (i, day) in d.days.enumerate() {
    if i > 0 { pagebreak() }
    head
    v(6pt)
    part("Вкладний аркуш касової книги", day)
    for n in day.notes {
      block(above: 6pt, text(weight: "bold", n))
    }
    if day.separate {
      pagebreak()
      head
      v(6pt)
    } else {
      cut-rule("ЛІНІЯ ВІДРІЗУ")
    }
    part("Звіт касира", day)
  }
}
