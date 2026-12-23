// Shared blocks of the print forms of the inventory module: `#import "/inventory.typ": *`.
// Data: mod_inventory::forms (Rust). Base blocks: /lib.typ.
#import "/lib.typ": *

/// The organization the form is drawn up by: full name and code (Art. 9 of Law 996-XIV).
#let org-block(p) = {
  if present(p) {
    text(weight: "bold", val(p, "fullName", default: val(p, "name")))
    if present(val(p, "code")) {
      linebreak()
      text(code-caption(p) + val(p, "code"))
    }
  }
}

/// «ЗАТВЕРДЖУЮ» of the head of the organization: position with the organization, a line for
/// the signature with the name, a line for the date.
///   a: (position, name, org)
#let approval-block(a) = {
  if present(a) {
    block(width: 100%, breakable: false, {
      text(weight: "bold", "ЗАТВЕРДЖУЮ")
      linebreak()
      val(a, "position")
      if present(val(a, "org")) [ #val(a, "org")]
      v(4pt)
      grid(
        columns: (1fr, 1.3fr),
        column-gutter: 3mm,
        row-gutter: 1.5pt,
        align: center + bottom,
        stroke: (x, y) => if y == 0 { (bottom: 0.5pt + black) } else { none },
        inset: (x, y) => if y == 0 { (bottom: 2pt) } else { 0pt },
        box(height: 1.5em), val(a, "name"),
        sig-caption("підпис"), sig-caption("власне ім'я, прізвище"),
      )
      v(3pt)
      "«____» ______________ 20____ р."
    })
  }
}

/// The head of a form: the organization on the left, «ЗАТВЕРДЖУЮ» on the right.
#let inv-head(org, approval: none) = {
  block(below: 4pt, grid(
    columns: (1fr, 66mm),
    column-gutter: 10mm,
    org-block(org),
    approval-block(approval),
  ))
}

/// A paragraph of the form's text (commission statements, receipts of the responsible person).
#let statement(t) = {
  if present(t) { block(above: 6pt, below: 6pt, t) }
}

/// Summary lines «label: **value**» with an optional bold title; absent values are skipped.
///   items: array of (label, value)
#let summary-lines(title, items) = {
  let rows = items.filter(i => present(i.at(1)))
  if rows.len() > 0 {
    block(above: 6pt, below: 8pt, breakable: false, {
      if present(title) {
        text(weight: "bold", title)
        v(2pt)
      }
      grid(
        columns: (auto, 1fr),
        column-gutter: 2mm,
        row-gutter: 4pt,
        ..rows.map(i => (i.at(0) + ":", text(weight: "bold", i.at(1)))).flatten(),
      )
    })
  }
}

/// A table of `print::data::Table` with a two-level header: `groups` gives the group title of
/// each column ("" — no group: the column title spans both header rows); adjacent columns with
/// the same group title share one header cell («Фактична наявність» over «кількість», «сума»).
/// The header (with the row of column numbers) repeats on every page.
#let grouped-table(t, groups) = {
  let n = t.widths.len()
  let ws = t.widths.map(width-of)
  let al = t.aligns.map(align-of)
  let numbers = t.at("numbers", default: false)
  let bold-rows = t.at("boldRows", default: ())
  let wrap = t.at("wrap", default: false)
  let bold(h) = text(weight: "bold", h)
  let upper = ()
  let lower = ()
  let i = 0
  while i < n {
    let g = groups.at(i, default: "")
    if present(g) {
      let span = 1
      while i + span < n and groups.at(i + span, default: "") == g { span += 1 }
      upper.push(table.cell(colspan: span, bold(g)))
      for j in range(i, i + span) { lower.push(bold(t.header.at(j))) }
      i += span
    } else {
      upper.push(table.cell(rowspan: 2, bold(t.header.at(i))))
      i += 1
    }
  }
  let head-rows = if numbers { 3 } else { 2 }
  set text(size: t.at("size", default: 80) / 10 * 1pt)
  set par(leading: 0.35em)
  table(
    columns: ws,
    inset: (x: 3pt, y: 2.6pt),
    align: (x, y) => if y < head-rows { center + horizon } else { al.at(x, default: left) + top },
    fill: (x, y) => if y < head-rows { header-fill } else { none },
    table.header(
      repeat: true,
      ..upper,
      ..lower,
      ..if numbers { range(1, n + 1).map(k => text(size: small-size, str(k))) } else { () },
    ),
    ..t.rows
      .enumerate()
      .map(((ri, r)) => range(n).map(ci => {
        let c = cell-text(r.at(ci, default: ""), al.at(ci, default: left), wrap: wrap)
        if ri in bold-rows { strong(c) } else { c }
      }))
      .flatten(),
  )
}
