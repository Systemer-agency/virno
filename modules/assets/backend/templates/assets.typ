// Shared blocks of the print forms of the assets module (mod_assets::forms):
// `#import "/assets.typ": *`. Blocks of /lib.typ are re-exported (among them `act-header` and
// `approve-block` of the official acts).
#import "/lib.typ": *

/// The title of an act: «АКТ № …», the kind of the act, «від …».
#let act-title(number, date, what) = align(center, block(above: 12pt, below: 10pt, {
  text(size: 13pt, weight: "bold", "АКТ № " + if present(number) { number } else { "______" })
  linebreak()
  text(size: 11pt, weight: "bold", what)
  linebreak()
  [від #date]
}))

/// A paragraph of the text of a form.
#let para(t) = if present(t) { block(above: 6pt, below: 6pt, par(justify: true, t)) }

/// A label: value table for cards (`rows` — array of `(label, value)`); empty values are kept
/// as blank cells to fill in by hand.
#let kv-table(rows, label-width: 62mm) = {
  set text(size: table-size + 0.5pt)
  set par(leading: 0.35em)
  table(
    columns: (label-width, 1fr),
    inset: (x: 3pt, y: 3pt),
    fill: (x, y) => if x == 0 { luma(245) } else { none },
    ..rows.map(r => (r.at(0), r.at(1))).flatten(),
  )
}

/// A table with blank rows to fill in by hand (results of liquidation): header, widths and the
/// number of rows.
#let blank-table(header, widths, count) = {
  set text(size: table-size)
  table(
    columns: widths.map(width-of),
    rows: (auto,) + (6mm,) * count,
    inset: (x: 3pt, y: 2.6pt),
    align: center + horizon,
    fill: (x, y) => if y == 0 { header-fill } else { none },
    table.header(..header.map(h => text(weight: "bold", h))),
    ..range(count * header.len()).map(_ => []),
  )
}
