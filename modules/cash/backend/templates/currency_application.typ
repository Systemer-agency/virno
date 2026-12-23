// currency_application — «Заява на купівлю (продаж) іноземної валюти»
// (currency_purchase, currency_sale). The form of the application is set by the bank
// (постанова Правління НБУ від 02.01.2019 № 2); the requisites are the ones banks require.
// Data: mod_cash::forms::CurrencyApplication. Blocks: /lib.typ, /cash.typ.
#import "/lib.typ": *
#import "/cash.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#align(right, block(width: 80mm, align(left, {
  labeled("До", d.bank, caption: "(найменування уповноваженого банку)")
})))

#align(center, block(above: 10pt, below: 10pt, {
  text(size: 13pt, weight: "bold")[#upper(d.title) № #d.number]
  linebreak()
  [від #d.date]
}))

#section("Заявник")
#block(below: 8pt, party-lines(d.applicant))

#let verb = if d.purchase { "купити" } else { "продати" }
#block(below: 6pt)[Просимо #verb іноземну валюту на міжбанківському валютному ринку України на таких умовах:]

#let row(l, v) = (text(l), v)
#table(
  columns: (62mm, 1fr),
  inset: (x: 4pt, y: 4.5pt),
  stroke: rule-stroke,
  align: (left + horizon, left + horizon),
  ..row("Валюта (код, назва)", strong[#d.currencyCode#if present(d.currencyNumeric) [ (#d.currencyNumeric)] — #d.currencyName]),
  ..row("Сума іноземної валюти", strong[#d.amount #d.currencyCode]),
  ..row("Сума словами", d.words),
  ..row(
    if d.purchase { "Курс купівлі, не вище (грн за 1 одиницю валюти)" } else { "Курс продажу, не нижче (грн за 1 одиницю валюти)" },
    strong(d.rate),
  ),
  ..row(if d.purchase { "Гривневий еквівалент (сума до списання)" } else { "Гривневий еквівалент (сума до зарахування)" }, strong[#d.uahAmount грн]),
  ..row("Гривневий еквівалент словами", d.uahWords),
  ..row(if d.purchase { "Мета купівлі валюти" } else { "Підстава (мета) продажу валюти" }, d.purpose),
)

#v(8pt)
#if d.purchase [
  Гривні для купівлі іноземної валюти просимо списати з нашого поточного рахунку
] else [
  Іноземну валюту для продажу просимо списати з нашого поточного рахунку в іноземній валюті
]
#labeled("№", text(weight: "bold", d.debitIban), caption: d.debitBank)
#if d.purchase [
  Куплену іноземну валюту просимо зарахувати на наш поточний рахунок в іноземній валюті
] else [
  Гривні від продажу іноземної валюти просимо зарахувати на наш поточний рахунок
]
#labeled("№", text(weight: "bold", d.creditIban), caption: d.creditBank)
#if present(d.commission) [
  Комісійну винагороду банку в сумі *#d.commission грн* просимо списати з поточного рахунку
  #labeled("№", text(weight: "bold", d.feeIban))
] else [
  Комісійну винагороду банку згідно з тарифами банку просимо списати з поточного рахунку
  #labeled("№", text(weight: "bold", d.feeIban))
]

#v(4pt)
#block[Підтверджуємо, що операція відповідає вимогам валютного законодавства України, а документи, які є підставою для операції, буде подано банку на його вимогу.]

#keep({
  v(8pt)
  grid(
    columns: (22mm, 1fr),
    column-gutter: 4mm,
    align: (left + horizon, left + top),
    [М. П.],
    grid(
      columns: (1fr, 1fr),
      column-gutter: 10mm,
      ..d.signatures.map(s => sign-line(s.at(0), s.at(1), caption: "(підпис, власне ім'я, прізвище)")),
    ),
  )
  v(10pt)
  hrule()
  v(4pt)
  text(weight: "bold", "Відмітки банку")
  v(6pt)
  grid(
    columns: (1fr, 1fr),
    column-gutter: 10mm,
    labeled("Заяву отримано", none, caption: "(«___» ____________ 20__ року, час)"),
    labeled("Курс виконання", none),
  )
  v(4pt)
  block(width: 60%, sign-line("Відповідальний працівник банку", none))
})
