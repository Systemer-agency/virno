// personal_card — «Особова картка працівника», типова форма № П-2 (наказ Держкомстату та
// Міністерства оборони України від 25.12.2009 № 495/656). Report `hr_personal_card` {org,
// employee, date}. Sections I–V, «Додаткові відомості» (a line, not a section) and «Дата і
// причина звільнення (підстава)» by the blank: розділ I пп. 1–12 as in the blank.
// Data: mod_payroll::forms::personnel::PersonalCardForm. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#let g = d.general
#let sec(t) = block(above: 7pt, below: 4pt, width: 100%, sticky: true, align(center, text(weight: "bold", size: base-size + 0.5pt, t)))
#let pairs(items) = table(
  columns: items.len(),
  inset: (x: 3pt, y: 3pt),
  align: center + horizon,
  fill: (x, y) => if y == 0 { header-fill } else { none },
  ..items.map(i => text(size: small-size + 0.5pt, i.at(0))),
  ..items.map(i => text(weight: "bold", i.at(1))),
)
#let item(n, label, value, caption: none) = labeled([#n. #label], value, caption: caption)

#official-head(d.org, d.formRef)
#v(2mm)
#align(center, pairs(d.head))
#v(2mm)
#align(center, block({
  text(size: 12pt, weight: "bold")[ОСОБОВА КАРТКА ПРАЦІВНИКА]
  linebreak()
  text(size: small-size + 0.5pt, fill: caption-fill, d.subtitle)
}))
#calc-lines(d.contract)

#sec[I. ЗАГАЛЬНІ ВІДОМОСТІ]
#item(1, [Прізвище, ім'я, по батькові], text(weight: "bold", g.name))
#grid(
  columns: (1fr, 1fr),
  column-gutter: 6mm,
  item(2, [Дата народження], g.birthDate),
  labeled([Місце народження], g.birthPlace),
)
#item(3, [Громадянство], g.citizenship)
// Перелік у дужках — дослівно за бланком (наказ № 495/656); освіта працівника — за його документом
#item(4, [Освіта], "", caption: "базова загальна середня, повна загальна середня, професійно-технічна, неповна вища, базова вища, повна вища")
#data-table(g.education)
#item(5, [Післядипломна професійна підготовка: навчання в аспірантурі ад'юнктурі докторантурі (необхідне відмітити х)], "")
#item(6, [Останнє місце роботи, посада (професія)], g.lastJob)
#item(7, [Стаж роботи станом на дату заповнення: загальний], g.stageGeneral)
#labeled([що дає право на надбавку за вислугу років], "")
#item(8, [Дата та причина звільнення (скорочення штатів; за власним бажанням, за прогул та інші порушення, невідповідність займаній посаді тощо)], "")
#item(9, [Відомості про отримання пенсії (у разі наявності вказати вид пенсійних виплат згідно з чинним законодавством)], "")
#item(10, [Родинний стан], g.marital)
#labeled([Склад сім'ї (найближчі родичі)], "")
#data-table(g.family)
// п. 11 бланка: адреса з номером контактного телефону — в одному пункті
#item(11, [Місце фактичного проживання (область, місто, район, вулиця, N будинку, квартири, номер контактного телефону, поштовий індекс)], {
  let parts = (g.addressActual, g.phone).filter(x => x != "")
  if parts.len() > 0 { parts.join(", ") } else { "" }
})
#item(12, [Місце проживання за державною реєстрацією], g.addressRegistered)
#labeled([Паспорт (серія, номер, ким виданий, дата видачі)], g.passport)

#sec[II. ВІДОМОСТІ ПРО ВІЙСЬКОВИЙ ОБЛІК]
#if d.military != none {
  calc-lines(d.military)
} else {
  note("Відомостей про військовий облік на дату заповнення немає.")
}

#sec[III. ПРОФЕСІЙНА ОСВІТА НА ВИРОБНИЦТВІ (ЗА РАХУНОК ПІДПРИЄМСТВА-РОБОТОДАВЦЯ)]
#line-table(
  widths: (18mm, 1fr, 24mm, 1fr, 22mm, 1fr),
  header: ("Дата", "Назва структурного підрозділу", "Період навчання", "Вид навчання", "Форма навчання", "Назва документа, що посвідчує професійну освіту, ким виданий"),
  aligns: (center, left, center, left, center, left),
  rows: (("", "", "", "", "", ""), ("", "", "", "", "", "")),
)

#sec[IV. ПРИЗНАЧЕННЯ І ПЕРЕВЕДЕННЯ]
#data-table(d.history)

#sec[V. ВІДПУСТКИ]
#data-table(d.vacations)
#if d.balances.len() > 0 {
  text(size: small-size + 1pt, weight: "bold")[Невикористані дні щорічних відпусток на дату заповнення:]
  calc-lines(d.balances)
}

#block(above: 7pt, below: 4pt, text(weight: "bold")[Додаткові відомості])
#for x in d.extra { block(above: 2pt, below: 2pt, x) }
#on-line("", "")

#keep({
  v(3mm)
  let dis = d.dismissal
  labeled([*Дата і причина звільнення*], if dis != none { dis.date + ", " + dis.reason + " (" + dis.order + ")" } else { "" }, caption: "(підстава)")
  v(2mm)
  signatures(d.signatures, columns: 2)
})
