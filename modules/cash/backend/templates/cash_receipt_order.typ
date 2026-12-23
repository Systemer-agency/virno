// cash_receipt_order — «Прибутковий касовий ордер» з квитанцією (cash_receipt).
// Typical form № КО-1: додаток 2 до Положення про ведення касових операцій у національній
// валюті в Україні (постанова Правління НБУ від 29.12.2017 № 148, пункт 25 розділу III); a
// currency cash desk prints «Форма № КО-1 (за зразком типової форми № КО-1)» with the NBU rate
// and the hryvnia equivalent (`fxText`) — the Положення covers only the national currency.
// Data: mod_cash::forms::CashReceiptOrder. Blocks: /lib.typ, /cash.typ.
#import "/lib.typ": *
#import "/cash.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-ref(d.formRef, code: d.formCode)

#let order = {
  grid(
    columns: (1fr, auto),
    column-gutter: 4mm,
    align: (left + bottom, right + bottom),
    text(size: small-size + 1pt)[Ідентифікаційний код в Єдиному державному реєстрі \ підприємств та організацій України],
    code-box(d.orgCode),
  )
  v(4pt)
  fill-line(d.orgName, caption: "(найменування підприємства/установи/організації)")
  align(center, block(above: 8pt, below: 8pt, {
    text(size: 12pt, weight: "bold")[#d.title № #d.number]
    linebreak()
    [від #d.date]
  }))
  line-table(
    widths: (11mm, 1fr, 1fr, 30mm, 1fr, 1fr),
    header: ("№ з/п", "Кореспондуючий рахунок, субрахунок", "Код аналітичного рахунку", d.sumTitle, "Код цільового призначення", "Примітки"),
    aligns: (center, center, center, right, center, left),
    rows: d.lines,
    numbers: true,
  )
  v(8pt)
  labeled("Прийнято від", d.receivedFrom)
  labeled("Підстава", d.basis)
  labeled("Сума", d.words, caption: "(словами)")
  if present(d.vatWords) { block(above: 0pt, below: 5pt, d.vatWords) }
  if present(d.at("fxText", default: none)) { block(above: 0pt, below: 5pt, d.at("fxText")) }
  labeled("Додатки:", d.attachment)
  v(6pt)
  sign-line("Головний бухгалтер", d.accountant)
  v(4pt)
  sign-line("Одержав касир", d.cashier)
}

#let receipt = {
  fill-line(d.orgName, caption: "(найменування підприємства/установи/організації)")
  block(above: 8pt, below: 8pt, {
    text(size: 12pt, weight: "bold", "Квитанція")
    linebreak()
    [до прибуткового касового ордера № #d.number]
    linebreak()
    [від #d.date]
  })
  labeled("Прийнято від", d.receivedFrom)
  labeled("Підстава", d.basis)
  labeled("Сума", d.words, caption: "(словами)")
  if present(d.vatWords) { block(above: 0pt, below: 5pt, d.vatWords) }
  if present(d.at("fxText", default: none)) { block(above: 0pt, below: 5pt, d.at("fxText")) }
  fill-line(text(weight: "bold", d.figures), align-value: right)
  v(10pt)
  align(center, "М. П.")
  v(10pt)
  sign-line("Головний бухгалтер", d.accountant)
  v(4pt)
  sign-line("Касир", d.cashier)
}

#grid(
  columns: (1fr, 8mm, 92mm),
  column-gutter: 3mm,
  stroke: (x, y) => if x == 1 { (left: (thickness: 0.5pt, dash: "dashed")) },
  order,
  cut-line(),
  receipt,
)
