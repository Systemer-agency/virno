// payment_instruction — «Платіжна інструкція» (bank_payment).
// Requisites: п. 37 розділу II Інструкції про безготівкові розрахунки в національній валюті
// користувачів платіжних послуг (постанова Правління НБУ від 29.07.2022 № 163) і додаток до неї
// («Указівки щодо особливостей заповнення реквізитів платіжної інструкції»). A payment from a
// currency account (`d.foreign`) adds the requisites of Положення НБУ № 216, п. 14: the address
// of the payer, the country and the city of its provider, the SWIFT/BIC, the charges and the
// country code of the payee; a value not filled in the cards or the document is a line to be
// filled in by hand (the charges — three boxes to mark).
// Data: mod_cash::forms::PaymentInstruction. Blocks: /lib.typ, /cash.typ.
#import "/lib.typ": *
#import "/cash.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#let label(t) = text(size: base-size - 0.5pt, t)
#let value(t) = text(weight: "bold", if present(t) { t } else { "" })

#grid(
  columns: (1fr, auto),
  align: (left + bottom, right + bottom),
  text(size: 14pt, weight: "bold")[#upper(d.title) № #d.number],
  [],
)
#v(6pt)
#grid(
  columns: (auto, 32mm, 12mm, auto, 32mm),
  column-gutter: 2mm,
  align: (left + bottom,) * 5,
  [Дата складання], fill-line(text(weight: "bold", d.date), align-value: center),
  [],
  [Дата валютування], fill-line(none),
)
#v(6pt)

#let row(l, v) = (label(l), v)
#let f = d.at("foreign", default: none)
#let by-hand = text(size: base-size - 1.5pt, "(заповнюється вручну)")
#let or-by-hand(t) = if present(t) { value(t) } else { by-hand }
#let when(cond, cells) = if cond { cells } else { () }
#let check-box = box(width: 2.5mm, height: 2.5mm, stroke: 0.5pt, baseline: 0.3mm)
#let checked-box = box(width: 2.5mm, height: 2.5mm, stroke: 0.5pt, baseline: 0.3mm, align(center + horizon, text(size: base-size - 2pt, weight: "bold", "X")))
// the charges (пп. 9): the code chosen in the document is marked, else the boxes and a hand line
#let charges-cell(code) = {
  let options = (("DEBT", "платник"), ("CRED", "отримувач"), ("SHAR", "розподілені"))
  let chosen = present(code)
  for (i, o) in options.enumerate() {
    if i > 0 { h(4mm) }
    if chosen and o.at(0) == code { checked-box } else { check-box }
    [ #o.at(0) (#o.at(1))]
  }
  if not chosen { [#h(4mm) #by-hand] }
}
#table(
  columns: (52mm, 1fr),
  inset: (x: 4pt, y: 5pt),
  stroke: rule-stroke,
  align: (left + horizon, left + horizon),
  ..row("Платник", value(d.payer.name)),
  ..when(f != none, row("Адреса платника", or-by-hand(if f != none { f.payerAddress }))),
  ..row("Код платника", code-box(d.payer.code)),
  ..row("Рахунок платника", text(weight: "bold", tracking: 0.5pt, d.payer.iban)),
  ..row("Надавач платіжних послуг платника", value(d.payer.bank)),
  ..when(f != none, row("Країна і місто надавача платіжних послуг платника", [#or-by-hand(if f != none { f.payerBankCountry }), місто: #or-by-hand(if f != none { f.at("payerBankCity", default: none) })])),
  ..when(f != none, row("SWIFT/BIC надавача платіжних послуг платника", or-by-hand(if f != none { f.payerSwift }))),
  table.cell(fill: header-fill, label("Сума")),
  table.cell(fill: header-fill, text(size: 12pt, weight: "bold", d.amount)),
  ..when(f != none, row("Комісії", charges-cell(if f != none { f.at("charges", default: none) }))),
  ..row("Отримувач", value(d.payee.name)),
  ..row("Код отримувача", code-box(d.payee.code)),
  ..when(f != none, row("Код країни отримувача", or-by-hand(if f != none { f.payeeCountry }))),
  ..row("Рахунок отримувача", text(weight: "bold", tracking: 0.5pt, d.payee.iban)),
  ..row("Надавач платіжних послуг отримувача", value(d.payee.bank)),
  ..when(f != none, row("SWIFT/BIC надавача платіжних послуг отримувача", or-by-hand(if f != none { f.at("payeeSwift", default: none) }))),
  ..row("Сума словами", d.words),
  ..row("Призначення платежу", d.purpose),
)

#keep({
  v(10pt)
  grid(
    columns: (22mm, 1fr),
    column-gutter: 4mm,
    align: (left + horizon, left + top),
    [М. П.],
    {
      text(weight: "bold", "Підписи платника")
      v(6pt)
      grid(
        columns: (1fr, 1fr),
        column-gutter: 10mm,
        ..d.signatures.map(s => sign-line(s.at(0), s.at(1), caption: "(підпис, власне ім'я, прізвище)")),
      )
    },
  )
  v(10pt)
  hrule()
  v(4pt)
  text(weight: "bold", "Відмітки надавача платіжних послуг платника")
  v(6pt)
  grid(
    columns: (1fr, 1fr),
    column-gutter: 10mm,
    labeled("Отримано", none, caption: "(«___» ____________ 20__ року)"),
    labeled("Виконано", none, caption: "(«___» ____________ 20__ року)"),
  )
  v(4pt)
  block(width: 60%, sign-line("Підпис надавача платіжних послуг", none, caption: "(підпис)"))
})
