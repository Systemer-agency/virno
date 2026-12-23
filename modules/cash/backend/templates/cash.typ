// Shared blocks of the cash module forms: `#import "/cash.typ": *`.
// Data: mod_cash::forms (Rust). Blocks: /lib.typ.
#import "/lib.typ": *

/// A filled-in line of an official form: the value written over an underline, with an optional
/// small caption under the line («(словами)», «(підпис, прізвище, ініціали)»).
#let fill-line(value, caption: none, align-value: left) = caption-line(value, caption: caption, align-to: align-value)

/// «Підпис: value» on one line: the label on the left, the filled-in line on the right.
#let labeled(label, value, caption: none, label-width: auto, align-value: left) = block(
  above: 4pt,
  below: 3pt,
  grid(
    columns: (label-width, 1fr),
    column-gutter: 2mm,
    align: (left + top, left + top),
    label,
    fill-line(value, caption: caption, align-value: align-value),
  ),
)

/// A signature line of an official form: «Головний бухгалтер ______ Шевченко М. П.» with the
/// caption under the line; the known name is printed at the right end of the line, the space
/// on the left is left for the signature.
#let sign-line(label, name, caption: "(підпис, прізвище, ініціали)", label-width: auto) = labeled(
  label,
  if present(name) { [#h(1fr)#name] } else { none },
  caption: caption,
  label-width: label-width,
)

/// A code in a frame (ЄДРПОУ, РНОКПП).
#let code-box(code) = box(
  stroke: 0.5pt + black,
  inset: (x: 4pt, y: 3pt),
  text(weight: "bold", tracking: 1.5pt, if present(code) { code } else { h(25mm) }),
)

/// The vertical cut line between an order and its receipt (КО-1).
#let cut-line() = align(center + horizon, rotate(-90deg, reflow: true, text(
  size: small-size,
  fill: caption-fill,
  tracking: 3pt,
  "ЛІНІЯ ВІДРІЗУ",
)))

/// The horizontal cut line between two parts of a sheet (КО-4).
#let cut-rule(label) = block(above: 8pt, below: 8pt, grid(
  columns: (1fr, auto, 1fr),
  column-gutter: 3mm,
  align: horizon,
  line(length: 100%, stroke: (thickness: 0.5pt, dash: "dashed")),
  text(size: small-size, fill: caption-fill, tracking: 2pt, label),
  line(length: 100%, stroke: (thickness: 0.5pt, dash: "dashed")),
))

/// The reference of an approved form in the top right corner followed by the form code line
/// («Типова форма № КО-1»).
#let official-ref(lines, code: none) = {
  form-ref(lines)
  if present(code) {
    align(right, block(above: 4pt, below: 6pt, text(size: small-size + 1pt, code)))
  }
}
