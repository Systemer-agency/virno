// policy_order — «Наказ про облікову політику»: the edition of the accounting policy in force
// on a date as the order that approves it. Data: print::policy_order::PolicyOrderForm.
//
// Закон № 996-XIV ст. 8 ч. 5 requires the agreement with the owner — the block «ПОГОДЖЕНО».
// The parts of the order and their sequence follow Правила організації діловодства та
// архівного зберігання документів (наказ Мін'юсту від 18.06.2015 № 1000/5, binding for
// enterprises of every form of ownership), розд. II гл. 10: п. 3 the heading «Про …», п. 4 the
// preamble and the operative part, п. 5 «НАКАЗУЮ:» in capitals on a new line, п. 6 clauses in
// Arabic numerals, п. 9 the control, п. 10 the date the order applies from in the text. The
// date, the place and the number on one line — with regard to ДСТУ 4163:2020 (гл. 1 п. 11; the
// text of the standard is not checked, unverified).
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)
// whole words: the text of the PDF stays searchable
#set text(hyphenate: false)

/// A blank to fill in by hand.
#let blank(width) = box(width: width, baseline: -1pt, line(length: 100%, stroke: 0.5pt))
/// «___» ____________ 20___ р.
#let blank-date = [«#blank(7mm)» #blank(26mm) 20#blank(7mm) р.]

/// A numbered clause: the number, the sentence, the norm in brackets.
#let clause(c) = block(above: 4pt, below: 4pt, grid(
  columns: (11mm, 1fr),
  column-gutter: 1mm,
  [#c.number.],
  par(justify: true, {
    c.text
    if present(c.norm) { text(fill: caption-fill)[ (#c.norm)] }
    [.]
  }),
))

#align(center, block(below: 7pt, text(size: 11pt, weight: "bold", d.org.name)))
#if present(d.org.code) {
  align(center, block(below: 12pt)[Код за #d.org.codeLabel #d.org.code])
}
#align(center, block(above: 10pt, below: 10pt, text(size: 14pt, weight: "bold", tracking: 3pt)[НАКАЗ]))

#grid(
  columns: (1fr, 1fr, 1fr),
  align: (left + bottom, center + bottom, right + bottom),
  if present(d.date) { d.date } else { blank-date },
  if present(d.place) { d.place } else { blank(40mm) },
  if present(d.number) { [№ #d.number] } else { [№ #blank(22mm)] },
)

#block(above: 12pt, below: 10pt, width: 62%, text(weight: "bold", d.title))

// The ground of a change is part of the preamble (Правила № 1000/5 розд. II гл. 10 п. 4).
#if d.change {
  if present(d.changeGround) {
    par(justify: true, first-line-indent: (amount: 10mm, all: true))[Підстава зміни облікової політики: #d.changeGround.]
  } else {
    block(below: 6pt)[Підстава зміни облікової політики: #blank(105mm)]
  }
}
#par(justify: true, first-line-indent: (amount: 10mm, all: true), d.preamble)

// The operative part — numbered clauses (гл. 10 п. 6, 9) — and the signatures are one block that
// does not break: the signature of the head never stands on a page without text of the order, and
// «ПОГОДЖЕНО» stays under it on the same page (Типова інструкція № 55 п. 63).
#block(breakable: false, width: 100%, {
  block(above: 9pt, below: 9pt, text(weight: "bold")[НАКАЗУЮ:])
  for p in d.points { clause((number: p.number, text: p.text.trim("."), norm: none)) }
  if present(d.appendixNote) {
    block(above: 6pt, par(justify: true, d.appendixNote))
  }

  v(8mm)
  sign-lines(d.head)

  // The agreement and the acquaintance one under the other, at the full width like the
  // signature of the head: in a half of the page a full name does not fit its line.
  v(7mm)
  text(weight: "bold")[ПОГОДЖЕНО]
  v(1pt)
  sig-caption(d.agreement.caption)
  v(5pt)
  sign-lines((position: "", name: ""))
  v(4pt)
  blank-date

  v(6mm)
  text(weight: "bold")[З наказом ознайомлений(а)]
  v(5pt)
  sign-lines(d.accountant)
  v(4pt)
  blank-date
})

// The policy the order approves: a page of its own with the stamp «ЗАТВЕРДЖЕНО» in the upper right
// corner (Правила № 1000/5 розд. II гл. 7 п. 1, 5; Типова інструкція № 55 п. 37).
#pagebreak(weak: true)
#align(right, block(width: 70mm, below: 12pt, align(left, {
  text(weight: "bold")[ЗАТВЕРДЖЕНО]
  linebreak()
  d.policy.approvedBy
  [ ]
  if present(d.date) [від #d.date] else [від #blank(18mm)]
  [ ]
  if present(d.number) [№ #d.number] else [№ #blank(12mm)]
})))
#align(center, block(above: 6pt, below: 7pt, text(size: 13pt, weight: "bold", tracking: 2pt, d.policy.title)))
#align(center, block(below: 6pt, d.org.name))
#align(center, block(below: 8pt, text(size: table-size)[(#d.policy.edition)]))
#block(below: 6pt, par(justify: true, text(size: table-size, style: "italic", d.policy.note)))

#for s in d.sections {
  block(above: 11pt, below: 5pt, sticky: true, {
    // the block of the tax decisions has no number
    if present(s.no) { text(weight: "bold", size: base-size + 1pt)[#s.no. #s.title] } else { text(weight: "bold", size: base-size + 1pt, s.title) }
    if present(s.notApplicable) [ — #s.notApplicable.]
  })
  if present(s.note) {
    block(above: 3pt, below: 5pt, sticky: true, text(size: table-size, style: "italic", s.note))
  }
  for c in s.clauses { clause(c) }
}

// Reference appendices: what the enterprise adopted elsewhere and the calculation applies.
#for a in d.appendices {
  pagebreak(weak: true)
  align(right, block(width: 62mm, below: 10pt, align(left, {
    [#a.label (довідковий)]
    linebreak()
    if present(d.appendixOf) { d.appendixOf } else [до наказу від #blank(18mm) № #blank(12mm)]
  })))
  align(center, block(above: 8pt, below: 8pt, text(size: 12pt, weight: "bold", a.title)))
  if present(a.note) {
    block(above: 3pt, below: 8pt, par(justify: true, text(size: table-size, style: "italic", a.note)))
  }
  for c in a.clauses { clause(c) }
}
