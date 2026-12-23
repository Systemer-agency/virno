// cash_payment_order — «Видатковий касовий ордер» (cash_expense).
// Typical form № КО-2: додаток 3 до Положення про ведення касових операцій у національній
// валюті в Україні (постанова Правління НБУ від 29.12.2017 № 148, пункт 26 розділу III).
// Data: mod_cash::forms::CashPaymentOrder. Blocks: /lib.typ, /cash.typ.
#import "/lib.typ": *
#import "/cash.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-ref(d.formRef, code: d.formCode)

// The full name of the organization takes the whole width (it does not fit next to the code
// box on one line), the identification code follows it as on КО-1.
#fill-line(d.orgName, caption: "(найменування підприємства/установи/організації)")
#v(4pt)
#grid(
  columns: (1fr, auto),
  column-gutter: 4mm,
  align: (right + bottom, right + bottom),
  text(size: small-size + 1pt)[Ідентифікаційний код в Єдиному державному реєстрі \ підприємств та організацій України],
  code-box(d.orgCode),
)

#align(center, block(above: 10pt, below: 8pt, {
  text(size: 12pt, weight: "bold")[#d.title № #d.number]
  linebreak()
  [від #d.date]
}))

#line-table(
  widths: (11mm, 1fr, 22mm, 1fr, 1fr, 30mm, 1fr),
  header: ("№ з/п", "Номер документа", "Дата складання", "Кореспондуючий рахунок, субрахунок", "Код аналітичного рахунку", d.sumTitle, "Код цільового призначення"),
  aligns: (center, center, center, center, center, right, center),
  rows: d.lines,
  numbers: true,
)

#v(8pt)
#labeled("Видати", d.issuedTo, caption: "(прізвище, ім'я, по батькові)")
#labeled("Підстава", d.basis)
#labeled("Сума", d.words, caption: "(словами)")
#if present(d.vatWords) { block(above: 0pt, below: 5pt, d.vatWords) }
#if present(d.at("fxText", default: none)) { block(above: 0pt, below: 5pt, d.at("fxText")) }
#labeled("Додаток:", d.attachment)

#keep({
  v(6pt)
  grid(
    columns: (1fr, 1fr),
    column-gutter: 10mm,
    sign-line("Керівник", d.director),
    sign-line("Головний бухгалтер", d.accountant),
  )
  v(8pt)
  labeled("Одержав", none, caption: "(сума словами)")
  grid(
    columns: (1fr, 1fr),
    column-gutter: 10mm,
    align: bottom,
    labeled("Дата", none, caption: "(«___» ____________ 20__ року)"),
    labeled("Підпис одержувача", none),
  )
  v(4pt)
  labeled(
    "За",
    d.idDocument,
    caption: "(найменування, номер, дата та місце видачі документа, який засвідчує особу одержувача)",
  )
  v(4pt)
  block(width: 60%, sign-line("Видав касир", d.cashier))
})
