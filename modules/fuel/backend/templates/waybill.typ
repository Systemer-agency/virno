// waybill_car / waybill_truck — «Подорожній лист службового легкового автомобіля» (і автобуса),
// «Подорожній лист вантажного автомобіля» (і спецавтомобіля), власні форми підприємства з
// реквізитами ст. 9 Закону № 996-XIV. Data: mod_fuel::forms::build_waybill. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)

#grid(
  columns: (1fr, 1fr),
  column-gutter: 8mm,
  info(..d.vehicle.map(i => (i.at(0), i.at(1)))),
  info(..d.driver.map(i => (i.at(0), i.at(1)))),
)

#let motion = {
  section("Рух транспортного засобу")
  data-table(d.motion)
}
#let fuel = {
  section("Пальне, л")
  data-table(d.fuel)
  if present(d.refuels) {
    data-table(d.refuels)
  }
}
// the truck form is landscape: motion and fuel side by side
#if d.landscape {
  grid(columns: (1fr, 1fr), column-gutter: 10mm, motion, fuel)
} else {
  motion
  fuel
}

#section("Маршрут")
#data-table(d.routes)
#if d.equipment.len() > 0 {
  info(..d.equipment.map(i => (i.at(0), i.at(1))))
}

#section("Розрахунок норми (МР ДП «ДержавтотрансНДІпроект», ред. 1 від 17.11.2023)")
#data-table(d.calc)

#info(
  ("Температура повітря, °C", d.temperature),
  ("Рахунок витрат", d.account),
  ("Перевитрата", d.overNorm),
  ("Примітка", d.comment),
)

#keep({
  grid(
    columns: (1fr, 1fr),
    column-gutter: 10mm,
    ..d.marks.map(m => block(above: 4pt, {
      text(weight: "bold", m)
      v(2pt)
      grid(
        columns: (18mm, 1fr),
        column-gutter: 3mm,
        row-gutter: 1.5pt,
        align: center + bottom,
        stroke: (x, y) => if y == 0 { (bottom: 0.5pt + black) } else { none },
        inset: (x, y) => if y == 0 { (bottom: 2pt) } else { 0pt },
        box(height: 1.3em), [],
        sig-caption("підпис"), sig-caption("власне ім'я, прізвище"),
      )
    })),
  )
  signatures(d.signatures, columns: if d.landscape { 4 } else { 2 })
})
