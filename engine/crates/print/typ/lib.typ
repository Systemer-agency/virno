// Shared blocks of print forms: `#import "/lib.typ": *`.
// Reference with examples: the print guide (section "lib.typ").
//
// All data comes from Rust already formatted (amounts "1 234,50", dates "15.03.2026"):
// the blocks only lay it out. Every block accepts strings and treats `none` / "" as absent.

#let base-size = 9pt
#let table-size = 8pt
#let small-size = 6.5pt
#let rule-stroke = 0.5pt + black
#let header-fill = luma(232)
#let caption-fill = luma(90)
#let watermark-fill = rgb(128, 128, 128, 64)

/// The language of the form: "UK", "EN" or "UK_EN" — set by `form` from
/// `frame.lang`; the blocks below read it in `context`.
#let print-lang = state("print-lang", "UK")

/// A label in the language of the form: `uk`, `en` or «uk / en» (strings; needs `context`).
#let tr-in(l, uk, en) = if l == "EN" { en } else if l == "UK_EN" and uk != en { uk + " / " + en } else { uk }

/// Whether a value is present (not none, not an empty string / array).
#let present(v) = v != none and v != "" and v != () and v != (:)

/// A dictionary value or a default (absent keys and empty strings give the default).
#let val(d, key, default: "") = {
  let v = d.at(key, default: none)
  if present(v) { v } else { default }
}

/// A formatted number with spaces between thousands («1 234 567,89»), with the currency after it
/// («40 600,00 грн»): `form` keeps it on one line. The match takes the whole words around the
/// number («-3 000,00», «(1 234)», «грн.,»): a show rule makes its match a separate text run,
/// so the runs are split only at spaces and the text of the PDF stays as it was.
#let number-pattern = "\\S*\\b\\d{1,3}(?: \\d{3})+(?:,\\d+)?(?: (?:грн|коп|USD|EUR)\\b)?\\S*|\\S*\\b\\d+,\\d+ (?:грн|коп|USD|EUR)\\b\\S*"
/// A long date «31 грудня 2024 р.»: `form` keeps it on one line (with the words around it, as
/// above).
#let date-pattern = "\\S*\\b\\d{1,2} (?:січня|лютого|березня|квітня|травня|червня|липня|серпня|вересня|жовтня|листопада|грудня) \\d{4} р\\.\\S*|\\b\\d{1,2} (?:January|February|March|April|May|June|July|August|September|October|November|December) \\d{4}\\b"

/// The page frame of a form: A4, margins, base font, footer "Сторінка X з Y" with the document
/// name on the right, an optional translucent diagonal watermark over the page.
///
/// `frame` (from `print::frame::*` in Rust): `(title, footer, watermark, landscape)`.
///   #show: form.with(d.frame)
#let form(frame, body) = {
  let landscape = frame.at("landscape", default: false) == true
  let paper = frame.at("paper", default: none)
  let footer-text = val(frame, "footer")
  let watermark = val(frame, "watermark", default: none)
  let lang = val(frame, "lang", default: "UK")
  let copy-note = val(frame, "copyNote", default: none)
  set document(title: val(frame, "title", default: none))
  set page(
    paper: if paper == none { "a4" } else { paper },
    flipped: landscape,
    margin: (left: 20mm, right: 15mm, top: 15mm, bottom: 17mm),
    footer-descent: 35%,
    footer: context {
      set text(size: small-size + 0.5pt, fill: caption-fill)
      grid(
        columns: (auto, 1fr),
        column-gutter: 8mm,
        {
          let n = counter(page).display()
          let total = str(counter(page).final().first())
          if lang == "EN" { [Page #n of #total] } else if lang == "UK_EN" {
            [Сторінка #n з #total · Page #n of #total]
          } else { [Сторінка #n з #total] }
        },
        align(right, footer-text),
      )
    },
    // in the foreground and translucent: table fills do not hide it, the text stays readable
    foreground: if watermark != none {
      // one line across the page diagonal; longer texts get a smaller size
      let size = if watermark.clusters().len() > 14 { 34pt } else { 54pt }
      place(center + horizon, rotate(
        if landscape { -28deg } else { -45deg },
        text(size: size, weight: "bold", fill: watermark-fill, tracking: 2pt, watermark),
      ))
    },
  )
  set text(font: "Liberation Sans", size: base-size, lang: if lang == "EN" { "en" } else { "uk" })
  set par(justify: false, leading: 0.45em, spacing: 0.7em)
  set table(stroke: rule-stroke)
  // numbers and dates are never broken across lines in running text: «40 600,00 грн»,
  // «31 грудня 2024 р.» (Rust formats them with plain spaces; table cells are boxed anyway)
  show regex(number-pattern): it => it.text.replace(" ", "\u{a0}")
  show regex(date-pattern): it => it.text.replace(" ", "\u{a0}")
  show "т. ч.": "т.\u{a0}ч."
  print-lang.update(lang)
  // an English-only copy of a primary document (Положення № 88 п. 1.4)
  if copy-note != none {
    block(width: 100%, stroke: rule-stroke, inset: 4pt, below: 6pt,
      text(size: small-size + 1pt, weight: "bold", copy-note))
  }
  body
}

/// Reference to the approved form in the top right corner: the approving act exactly as the
/// form states it, then the form code. `lines` — an array of strings, e.g. for КО-1 (додаток 2
/// до Положення про ведення касових операцій у національній валюті в Україні, постанова
/// Правління НБУ від 29.12.2017 № 148):
///   #form-ref(("Додаток 2", "до Положення про ведення касових операцій",
///              "у національній валюті в Україні", "(пункт 25 розділу III)",
///              "Типова форма № КО-1"))
#let form-ref(lines) = {
  if present(lines) {
    align(right, block(width: 75mm, align(left, text(size: small-size + 0.5pt, lines.join("\n")))))
  }
}

/// The organization line above the title: name and code.
///   #org-line(d.supplier)
#let org-line(p) = {
  if present(p) {
    let code = if present(val(p, "code")) { ", " + val(p, "codeLabel") + " " + val(p, "code") } else { "" }
    block(below: 6pt, text(size: base-size)[#val(p, "fullName", default: val(p, "name"))#code])
  }
}

/// The title lines of a multilingual form (`print::lang::title_lines`): the first one in bold
/// 13 pt, the translation under it in bold 11 pt, then an optional subtitle line.
///   #doc-titles(d.titles, subtitle: d.subtitle)
#let doc-titles(titles, subtitle: none) = {
  align(center, block(above: 8pt, below: 10pt, {
    for (i, t) in titles.enumerate() {
      if i > 0 { linebreak() }
      text(size: if i == 0 { 13pt } else { 11pt }, weight: "bold", t)
    }
    if present(subtitle) {
      linebreak()
      text(size: base-size, subtitle)
    }
  }))
}

/// Paragraphs of a long text in the languages of the form (`print::lang::paragraphs`): one
/// paragraph, or the Ukrainian text and its English translation side by side.
///   #texts(d.preamble)
#let texts(ps, below: 8pt) = {
  let ps = if type(ps) == str { (ps,) } else { ps }
  // no hyphenation: the words of a translation stay whole (and searchable in the PDF)
  set text(hyphenate: false)
  if ps.len() == 2 {
    block(below: below, grid(columns: (1fr, 1fr), column-gutter: 6mm,
      par(justify: true, ps.at(0)), par(justify: true, ps.at(1))))
  } else if ps.len() == 1 {
    block(below: below, par(justify: true, ps.at(0)))
  }
}

/// The title "Назва № … від …" centered, with an optional subtitle line.
///   #doc-title("Видаткова накладна", number: "РН-000012", date: "15 березня 2026 р.")
#let doc-title(title, number: none, date: none, subtitle: none) = {
  let t = title
  if present(number) { t += " № " + number }
  if present(date) { t += " від " + date }
  align(center, block(above: 8pt, below: 10pt, {
    text(size: 13pt, weight: "bold", t)
    if present(subtitle) {
      linebreak()
      text(size: base-size, subtitle)
    }
  }))
}

/// Lines of requisites of a party (Rust `engine::Party` serialized): full name, codes and tax
/// status, address, bank account, phone — in the language of the form (`print-lang`): the
/// English name, address, tax status and bank of the party (`nameEn`, `addressEn`,
/// `taxStatusEn`, `bankEn`, SWIFT and the intermediary bank).
/// The caption of the code of a party: «код за ЄДРПОУ » of a legal entity, the label of the code
/// otherwise (`РНОКПП` of an individual), with a space before the code.
#let code-caption(p) = if val(p, "codeLabel") == "ЄДРПОУ" { "код за ЄДРПОУ " } else { val(p, "codeLabel") + " " }

/// Footnote 5 of the blanks of the tax invoice and of the adjustment (наказ Мінфіну № 1307): the
/// sources of the tax number of a party by the register it belongs to (Порядок № 1588).
#let tax-number-sources = [Зазначається код ознаки джерела податкового номера відповідно до реєстру, якому належить податковий номер особи: 1 — Єдиний державний реєстр підприємств та організацій України (ЄДРПОУ); 2 — Державний реєстр фізичних осіб — платників податків (ДРФО); 3 — реєстраційний (обліковий) номер платника податків, який присвоюється контролюючими органами (для платників податків, які не включені до ЄДРПОУ); 4 — серія (за наявності) та номер паспорта (для громадян України, до паспортів яких внесена відмітка, що свідчить про наявність права здійснювати будь-які платежі за серією та номером паспорта).]

#let party-lines(p) = context {
  let l = print-lang.get()
  let uk = l != "EN"
  let en = l != "UK"
  let tr(a, b) = tr-in(l, a, b)
  let lines = ()
  let name = val(p, "fullName", default: val(p, "name"))
  let name-en = val(p, "nameEn", default: name)
  if uk { lines.push(text(weight: "bold", name)) }
  if en and (not uk or name-en != name) { lines.push(text(weight: if uk { "regular" } else { "bold" }, name-en)) }
  let codes = ()
  if present(val(p, "code")) {
    let label = if val(p, "codeLabel") == "Реєстраційний номер" {
      tr("реєстраційний номер", "registration No.")
    } else if val(p, "codeLabel") == "ЄДРПОУ" {
      tr("код за ЄДРПОУ", "EDRPOU code")
    } else if val(p, "codeLabel") == "РНОКПП" {
      tr("РНОКПП", "taxpayer ID (RNOKPP)")
    } else { val(p, "codeLabel") }
    codes.push(label + " " + val(p, "code"))
  }
  if present(val(p, "ipn")) { codes.push(tr("ІПН", "VAT ID") + " " + val(p, "ipn")) }
  let status = if l == "EN" { val(p, "taxStatusEn") } else if l == "UK_EN" and present(val(p, "taxStatusEn")) and present(val(p, "taxStatus")) {
    val(p, "taxStatus") + " / " + val(p, "taxStatusEn")
  } else { val(p, "taxStatus") }
  if present(status) { codes.push(status) }
  if codes.len() > 0 { lines.push(codes.join(", ")) }
  let address = val(p, "address")
  let address-en = val(p, "addressEn", default: address)
  if l == "EN" {
    if present(address-en) { lines.push("Address: " + address-en) }
  } else {
    if present(address) {
      lines.push(if l == "UK_EN" and address-en == address { "Адреса / Address: " } else { "Адреса: " } + address)
    }
    if l == "UK_EN" and present(address-en) and address-en != address { lines.push("Address: " + address-en) }
  }
  // the country of registration of a nonresident its address does not name
  let country = val(p, "country")
  let country-en = val(p, "countryEn")
  if l == "EN" {
    if present(country-en) { lines.push("Country: " + country-en) }
  } else if l == "UK_EN" and (present(country) or present(country-en)) {
    let both = if present(country) and present(country-en) { country + " / " + country-en } else if present(country) { country } else { country-en }
    lines.push("Країна / Country: " + both)
  } else if present(country) {
    lines.push("Країна: " + country)
  }
  if present(val(p, "iban")) {
    if uk {
      let bank = "IBAN " + val(p, "iban")
      if present(val(p, "bank")) { bank += " у " + val(p, "bank") }
      if present(val(p, "mfo")) { bank += ", МФО " + val(p, "mfo") }
      if not en and present(val(p, "swift")) { bank += ", SWIFT " + val(p, "swift") }
      lines.push(bank)
    }
    if en {
      let bank = if uk { "" } else { "IBAN " + val(p, "iban") }
      let bank-name = val(p, "bankEn", default: val(p, "bank"))
      let parts = ()
      if present(bank-name) { parts.push("Bank: " + bank-name) }
      if present(val(p, "swift")) { parts.push("SWIFT " + val(p, "swift")) }
      if parts.len() > 0 { bank = if bank == "" { parts.join(", ") } else { bank + ", " + parts.join(", ") } }
      if bank != "" { lines.push(bank) }
    }
    if present(val(p, "intermediaryBank")) {
      let mid = tr("Банк-посередник", "Intermediary bank") + ": " + val(p, "intermediaryBank")
      if present(val(p, "intermediarySwift")) { mid += ", SWIFT " + val(p, "intermediarySwift") }
      if present(val(p, "intermediaryAccount")) { mid += ", " + tr("рахунок", "account") + " " + val(p, "intermediaryAccount") }
      lines.push(mid)
    }
  }
  let contacts = ()
  if present(val(p, "phone")) { contacts.push(tr("тел.", "tel.") + " " + val(p, "phone")) }
  if present(val(p, "email")) { contacts.push("e-mail " + val(p, "email")) }
  if contacts.len() > 0 { lines.push(contacts.join(", ")) }
  lines.join(linebreak())
}

/// Parties of a document with their requisites: each argument is `(label, party)`.
///   #parties(("Постачальник", d.supplier), ("Покупець", d.buyer))
#let parties(..items) = {
  let rows = items.pos().filter(i => present(i.at(1)))
  block(below: 8pt, grid(
    columns: (30mm, 1fr),
    column-gutter: 3mm,
    row-gutter: 6pt,
    ..rows.map(i => (text(weight: "bold", i.at(0) + ":"), party-lines(i.at(1)))).flatten(),
  ))
}

/// Label–value lines (contract, warehouse, basis, …); absent values are skipped.
/// Each argument is `(label, value)`.
///   #info(("Договір", d.contract), ("Склад", d.warehouse))
#let info(..items) = {
  let rows = items.pos().filter(i => present(i.at(1)))
  if rows.len() > 0 {
    let labels = rows.map(i => text(weight: "bold", i.at(0) + ":"))
    // the label column is as wide as the parties block (30 mm) or the longest label (≤ 60 mm)
    context {
      let w = calc.min(60mm, calc.max(30mm, ..labels.map(l => measure(l).width)))
      block(below: 8pt, grid(
        columns: (w, 1fr),
        column-gutter: 3mm,
        row-gutter: 4pt,
        ..rows.zip(labels).map(((i, l)) => (l, [#i.at(1)])).flatten(),
      ))
    }
  }
}

/// A table cell: right/center aligned cells never wrap (numbers stay on one line).
#let cell-text(v, a, wrap: false) = {
  let s = if v == none { "" } else if type(v) == str { v } else { str(v) }
  if not wrap and (a == right or a == center) { box(s) } else { s }
}

/// A column width from data: "1fr", "2fr", "24mm", "auto" (lengths pass through).
#let width-of(w) = {
  if type(w) != str { w }
  else if w == "auto" { auto }
  else if w.ends-with("fr") { float(w.slice(0, -2)) * 1fr }
  else if w.ends-with("mm") { float(w.slice(0, -2)) * 1mm }
  else if w.ends-with("pt") { float(w.slice(0, -2)) * 1pt }
  else { 1fr }
}

/// An alignment from data: "left", "center", "right" (alignments pass through).
#let align-of(a) = {
  if type(a) != str { a }
  else if a == "right" { right }
  else if a == "center" { center }
  else { left }
}

/// Conditional formatting of a cell (`CellStyle` of a report row):
/// red, bold, light yellow background, grey, green, orange.
#let styled-cell(c, style) = {
  if style == "NEGATIVE" { text(fill: rgb("#C00000"), c) }
  else if style == "BOLD" { strong(c) }
  else if style == "HIGHLIGHT" { highlight(fill: rgb("#FFF2CC"), c) }
  else if style == "MUTED" { text(fill: rgb("#808080"), c) }
  else if style == "GOOD" { text(fill: rgb("#006100"), c) }
  else if style == "WARNING" { text(fill: rgb("#9C5700"), c) }
  else { c }
}

/// A table of lines with a header repeated on every page.
///   widths:  column widths, e.g. (8mm, 1fr, 12mm, 18mm) or ("8mm", "1fr", …)
///   header:  column titles (strings)
///   aligns:  alignment per column (left/center/right or "left"/…), default left
///   rows:    array of rows, each an array of strings (one per column)
///   numbers: add the row "1 2 3 …" of column numbers under the header (official forms); an
///            array gives the numbers to print (columns of a part of a split table)
///   bold-rows: indexes of rows printed in bold (totals and groups inside a table)
///   levels:  indentation level per row (hierarchies): the first left-aligned column is
///            indented by 3 mm per level (not a centered or right-aligned code column)
///   size:    font size of the table
///   wrap:    numbers may wrap (tables too wide for the page)
///   groups:  two-tier header: runs `(label, span)` over the columns; a run without a label is a
///            column whose title takes both tiers (registers of the наказ № 356)
///   styles:  conditional formatting `(row, column, style)` of cells (see `styled-cell`)
#let line-table(
  widths: (),
  header: (),
  aligns: none,
  rows: (),
  numbers: false,
  bold-rows: (),
  levels: (),
  size: table-size,
  wrap: false,
  groups: none,
  styles: (),
) = {
  let n = widths.len()
  let grouped = groups != none and groups.len() > 0
  let ws = widths.map(width-of)
  let al = if aligns == none { (left,) * n } else { aligns.map(align-of) }
  let number-labels = if type(numbers) == array { numbers } else if numbers == true {
    range(1, n + 1).map(str)
  } else { () }
  let head-rows = (if grouped { 2 } else { 1 }) + (if number-labels.len() > 0 { 1 } else { 0 })
  let head-cells = if grouped {
    let first = ()
    let second = ()
    let i = 0
    for g in groups {
      let label = g.at(0)
      let span = g.at(1)
      if label == none {
        first.push(table.cell(rowspan: 2, text(weight: "bold", header.at(i))))
      } else {
        first.push(table.cell(colspan: span, text(weight: "bold", label)))
        for k in range(i, i + span) { second.push(text(weight: "bold", header.at(k))) }
      }
      i += span
    }
    first + second
  } else {
    header.map(h => text(weight: "bold", h))
  }
  let indent-col = al.position(a => a == left)
  set text(size: size)
  set par(leading: 0.35em)
  table(
    columns: ws,
    inset: (x: 3pt, y: 2.6pt),
    align: (x, y) => if y < head-rows { center + horizon } else { al.at(x, default: left) + top },
    fill: (x, y) => if y < head-rows { header-fill } else { none },
    table.header(
      repeat: true,
      ..head-cells,
      ..number-labels.map(i => text(size: small-size, i)),
    ),
    ..rows
      .enumerate()
      .map(((ri, r)) => range(n).map(ci => {
        let c = cell-text(r.at(ci, default: ""), al.at(ci, default: left), wrap: wrap)
        let level = levels.at(ri, default: 0)
        if ci == indent-col and level > 0 { c = pad(left: level * 3mm, c) }
        if styles.len() > 0 {
          let st = styles.find(s => s.at(0) == ri and s.at(1) == ci)
          if st != none { c = styled-cell(c, st.at(2)) }
        }
        if ri in bold-rows { strong(c) } else { c }
      }))
      .flatten(),
  )
}

/// A table from data built in Rust (`print::data::Table::to_json`):
/// `(header, widths, aligns, rows, boldRows, levels, size, numbers, parts)`, `size` in tenths of
/// a point. A table too wide for the page comes split into `parts` (columns repeating the key
/// columns): they are printed one after another, each under its caption «Частина 1 з 2 (…)».
///   #data-table(d.lines)
#let data-table(t) = {
  let one(t) = line-table(
    widths: t.widths,
    header: t.header,
    aligns: t.aligns,
    rows: t.rows,
    numbers: t.at("numbers", default: false),
    bold-rows: t.at("boldRows", default: ()),
    levels: t.at("levels", default: ()),
    size: t.at("size", default: 80) / 10 * 1pt,
    wrap: t.at("wrap", default: false),
    groups: t.at("groups", default: none),
    styles: t.at("styles", default: ()),
  )
  let parts = t.at("parts", default: ())
  if parts.len() == 0 { one(t) } else {
    for (i, p) in parts.enumerate() {
      block(above: if i == 0 { 4pt } else { 10pt }, below: 3pt, sticky: true,
        text(size: small-size + 1pt, weight: "bold", fill: caption-fill, p.caption))
      one(p)
    }
  }
}

/// Totals under a table, right aligned: each argument is `(label, value)`; absent values are
/// skipped.
///   #totals(("Разом без ПДВ", "1 000,00"), ("ПДВ", "200,00"), ("Усього з ПДВ", "1 200,00"))
#let totals(..items) = {
  let rows = items.pos().filter(i => present(i.at(1)))
  align(right, block(above: 5pt, below: 6pt, grid(
    columns: (auto, auto),
    column-gutter: 4mm,
    row-gutter: 4pt,
    align: (right, right),
    ..rows.map(i => (text(weight: "bold", i.at(0) + ":"), box(text(weight: "bold", i.at(1))))).flatten(),
  )))
}

/// The amount in words with an optional VAT line:
///   #amount-words("Одна тисяча двісті гривень 00 копійок", vat: "у т. ч. ПДВ: двісті гривень 00 копійок")
/// `words` and `vat` may be arrays of the lines of a multilingual form (Ukrainian, English).
#let amount-words(words, label: "Усього на суму", vat: none) = {
  let words = if type(words) == str { (words,) } else { words }
  let vat = if vat == none or type(vat) == str { if present(vat) { (vat,) } else { () } } else { vat }
  block(above: 6pt, below: 8pt, {
    [#label: ]
    for (i, w) in words.enumerate() {
      if i > 0 { linebreak() }
      text(weight: "bold", w)
    }
    for v in vat.filter(present) {
      linebreak()
      v
    }
  })
}

/// A caption under a signature line ("посада", "підпис", "власне ім'я, прізвище").
#let sig-caption(t) = text(size: small-size, fill: caption-fill, t)

/// A value over a line with a small caption under it («прізвище, ім'я, по батькові»,
/// «(словами)»): the one block of the filled-in lines of every form. A long value wraps and
/// moves what is under it down; a blank one leaves the line to fill in by hand.
//
// `above` is not zero: a grid gives no space after itself, so the line that follows a row of
// lines was written over the captions of the row (П-1, the notices). The empty box is the height
// of a capital of the font (0.688 em): a blank, a word and a digit keep the lines of one row on
// one level, and a line with a value is no higher than its text — a taller box moved an order of
// one page onto a second (scenario payroll/explain/print-vacation-100).
#let caption-line(value, caption: none, align-to: left) = block(width: 100%, above: 5pt, below: 5pt, {
  block(
    width: 100%,
    above: 0pt,
    below: 1.5pt,
    inset: (bottom: 2pt, x: 1pt),
    stroke: (bottom: rule-stroke),
    align(align-to, [#box(height: 0.7em)#if present(value) { value }]),
  )
  if present(caption) { align(center, sig-caption(caption)) }
})

/// The lines «посада», «підпис», «власне ім'я, прізвище» of a signature with the known values
/// written above them.
#let sign-lines(s) = grid(
    // the name «Власне ім'я ПРІЗВИЩЕ» is wider than «Прізвище І. П.»: in a row of
    // two signatures the columns keep «Головний бухгалтер» (29,7 mm at 9 pt) and «Петро
    // ПЕТРЕНКО» (27,1 mm) on one line; a longer name wraps, the lines stay level
    columns: (1.1fr, 16mm, 1fr),
    column-gutter: 3mm,
    row-gutter: 1.5pt,
    align: center + bottom,
    stroke: (x, y) => if y == 0 { (bottom: 0.5pt + black) } else { none },
    inset: (x, y) => if y == 0 { (bottom: 2pt) } else { 0pt },
    val(s, "position"), box(height: 1.5em), val(s, "name"),
    context {
      let l = print-lang.get()
      sig-caption(tr-in(l, "посада", "position"))
    },
    context { sig-caption(tr-in(print-lang.get(), "підпис", "signature")) },
    context { sig-caption(tr-in(print-lang.get(), "власне ім'я, прізвище", "name")) },
  )

/// The note under a signature («за довіреністю № ___ від ___»).
#let sign-note(s) = text(size: small-size + 1pt, val(s, "note"))

/// One signature: `(role, position, name, note?)` — the role in bold, then the lines «посада»,
/// «підпис», «власне ім'я, прізвище» with the known values written above them; `note` (e.g.
/// «за довіреністю № ___ від ___») is printed under it.
#let sign-block(s) = block(width: 100%, breakable: false, {
  if present(val(s, "role")) {
    text(weight: "bold", val(s, "role"))
    v(1pt)
  }
  sign-lines(s)
  if present(val(s, "note")) {
    v(3pt)
    sign-note(s)
  }
})

/// Signatures of the persons responsible for the operation (Art. 9 of Law 996-XIV: positions,
/// signatures, names). `items` — array of `(role, position, name, note?)` dictionaries
/// (`print::signature` in Rust); `columns` — 1 or 2 signatures per row.
///   #signatures(d.signatures, columns: 2)
///
/// The signatures of one row share their lines: a role or a name taking two lines does not push
/// its signature line below the others (roles and lines are aligned to the bottom).
#let signatures(items, columns: 2) = {
  if present(items) {
    let cells = ()
    let gutters = ()
    for (ri, chunk) in items.chunks(columns).enumerate() {
      let blank = ([],) * (columns - chunk.len())
      if ri > 0 { gutters.push(10pt) }
      if chunk.any(s => present(val(s, "role"))) {
        cells += chunk.map(s => grid.cell(align: left + bottom,
          if present(val(s, "role")) { text(weight: "bold", val(s, "role")) })) + blank
        gutters.push(3pt)
      }
      // aligned to the bottom: a name on two lines («Анна-Марія Д'ЯЧЕНКО-КОВАЛЬ») does not push
      // its signature line below the others of the row
      cells += chunk.map(s => grid.cell(align: bottom, sign-lines(s))) + blank
      if chunk.any(s => present(val(s, "note"))) {
        gutters.push(3pt)
        cells += chunk.map(s => if present(val(s, "note")) { sign-note(s) }) + blank
      }
    }
    block(above: 10pt, breakable: false, grid(
      columns: (1fr,) * columns,
      column-gutter: 10mm,
      row-gutter: gutters + (0pt,),
      ..cells,
    ))
  }
}

/// Keeps a block on one page (totals with signatures are not separated when possible).
#let keep(body) = block(breakable: false, width: 100%, body)

/// A small grey note (footnotes of forms).
#let note(t) = {
  if present(t) { block(above: 4pt, text(size: small-size + 0.5pt, fill: caption-fill, t)) }
}

/// A section heading inside a form ("Бухгалтерські проводки").
#let section(t) = block(above: 10pt, below: 5pt, text(weight: "bold", size: base-size + 1pt, t))

/// A thin horizontal rule.
#let hrule() = line(length: 100%, stroke: 0.5pt)

/// «ЗАТВЕРДЖУЮ» of the head of the enterprise (acts ОЗ-1, ОЗ-3, write-off and inventory acts):
/// the position over a line, lines for the signature and the name, a line for the date.
/// `a` — `(position, name, org?)`; `org` is printed after the position.
///   #approve-block((position: "Директор", name: "Олег БОНДАРЕНКО"))
#let approve-block(a) = block(breakable: false, width: 100%, {
  text(weight: "bold", "ЗАТВЕРДЖУЮ")
  v(3pt)
  let position = val(a, "position")
  if present(val(a, "org")) { position = (position + " " + val(a, "org")).trim() }
  grid(
    columns: (1fr,),
    row-gutter: 1.5pt,
    align: center + bottom,
    stroke: (x, y) => if y == 0 { (bottom: 0.5pt + black) } else { none },
    inset: (x, y) => if y == 0 { (bottom: 2pt) } else { 0pt },
    position,
    sig-caption("посада"),
  )
  v(4pt)
  grid(
    columns: (18mm, 1fr),
    column-gutter: 3mm,
    row-gutter: 1.5pt,
    align: center + bottom,
    stroke: (x, y) => if y == 0 { (bottom: 0.5pt + black) } else { none },
    inset: (x, y) => if y == 0 { (bottom: 2pt) } else { 0pt },
    box(height: 1.5em), val(a, "name"),
    sig-caption("підпис"), sig-caption("власне ім'я, прізвище"),
  )
  v(5pt)
  [«#box(width: 7mm, line(length: 100%, stroke: 0.5pt))» #box(width: 26mm, line(length: 100%, stroke: 0.5pt)) 20#box(width: 7mm, line(length: 100%, stroke: 0.5pt)) р.]
})

/// The head of an official act: the enterprise with its ЄДРПОУ code and address on the left,
/// «ЗАТВЕРДЖУЮ» on the right (`approve` may be none). `org` — a party (`engine::Party`).
///   #act-header(d.org, d.approve)
#let act-header(org, approve) = grid(
  columns: (1fr, 62mm),
  column-gutter: 10mm,
  {
    text(weight: "bold", val(org, "fullName", default: val(org, "name")))
    linebreak()
    sig-caption("(найменування підприємства, установи, організації)")
    if present(val(org, "code")) {
      linebreak()
      [Ідентифікаційний код за ЄДРПОУ: #text(weight: "bold", val(org, "code"))]
    }
    if present(val(org, "address")) {
      linebreak()
      [Адреса: #val(org, "address")]
    }
  },
  if present(approve) { approve-block(approve) },
)
