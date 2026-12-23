// reconciliation_act — «Акт звірки взаєморозрахунків» / Statement of Account Reconciliation
// (report reconciliation_act), in Ukrainian, English or both.
// Data: mod_trade::reports::reconciliation_act::print. Blocks: /lib.typ.
// Two-sided table: the left half is the organization's data, the right half is filled in by
// the counterparty. A currency act: our side in the currency of the contract and in hryvnias,
// the counterparty's side in the currency (landscape).
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#align(center, block(above: 4pt, below: 10pt, {
  for (i, t) in d.titles.enumerate() {
    if i > 0 { linebreak() }
    text(size: if i == 0 { 13pt } else { 11pt }, weight: "bold", t)
  }
  linebreak()
  d.period
  linebreak()
  d.subject
  if present(val(d, "currencyLine")) {
    linebreak()
    d.currencyLine
  }
}))

#parties(..d.parties.map(p => (p.at(0), p.at(1))))

#texts(d.preamble)

#let ours = d.header.len()
#let theirs = d.theirHeader.len()
#let num(s) = box(s)
// the cells of our side (filled) or of the counterparty (blank): a total row spans the date and
// the document columns
#let side-cells(r, n, filled) = {
  let c = r.cells
  let bold(x) = if r.total { strong(x) } else { x }
  if not filled {
    if r.total { (table.cell(colspan: 2, []),) + ([],) * (n - 2) } else { ([],) * n }
  } else if r.total {
    (table.cell(colspan: 2, align: left + top, bold(c.at(1))),) + c.slice(2, n).map(x => bold(num(x)))
  } else {
    (num(c.at(0)), c.at(1)) + c.slice(2, n).map(num)
  }
}

#{
  set text(size: 7.5pt)
  set par(leading: 0.35em)
  let side-widths(n) = (15mm, 1fr) + (18mm,) * (n - 2)
  table(
    columns: side-widths(ours) + side-widths(theirs),
    inset: (x: 2.5pt, y: 2.6pt),
    align: (x, y) => {
      let k = if x < ours { x } else { x - ours }
      if y < 2 { center + horizon } else if k >= 2 { right + top } else if k == 0 { center + top } else { left + top }
    },
    fill: (x, y) => if y < 2 { header-fill } else { none },
    table.header(
      repeat: true,
      table.cell(colspan: ours, text(weight: "bold", d.ourSide)),
      table.cell(colspan: theirs, text(weight: "bold", d.theirSide)),
      ..(d.header + d.theirHeader).map(h => text(weight: "bold", h)),
    ),
    ..d.rows.map(r => side-cells(r, ours, true) + side-cells(r, theirs, false)).flatten(),
  )
}

#keep({
  v(6pt)
  let concl = if type(d.conclusion) == str { (d.conclusion,) } else { d.conclusion }
  for c in concl { block(below: 4pt, text(weight: "bold", c)) }
  let their = if type(d.theirConclusion) == str { (d.theirConclusion,) } else { d.theirConclusion }
  for (i, c) in their.enumerate() { block(below: if i == their.len() - 1 { 6pt } else { 3pt }, c) }
  signatures(d.signatures, columns: 2)
})
