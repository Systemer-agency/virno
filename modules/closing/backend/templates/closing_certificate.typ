// closing_certificate — «Довідка-розрахунок закриття місяця» of the document month_closing.
// Data: mod_closing::forms::ClosingCertificate. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("Кроки закриття")
#data-table(d.steps)
#if present(d.notApplicable) { note(d.notApplicable) }

#if present(d.results) {
  section("Результати перевірок і розрахунків")
  for r in d.results {
    block(above: 6pt, below: 3pt, breakable: false, {
      text(weight: "bold", r.step)
      set text(size: 8pt)
      for item in r.items {
        block(above: 3pt, below: 0pt, inset: (left: 4mm), {
          if present(item.severity) { text(weight: "bold", item.severity + ": ") }
          item.text
        })
      }
    })
  }
}

#section("Бухгалтерські проводки")
#if present(d.groups) {
  for g in d.groups {
    block(above: 8pt, below: 3pt, sticky: true, text(weight: "bold", g.title))
    data-table(g.table)
  }
} else if d.posted {
  note("Кроки закриття не сформували бухгалтерських проводок.")
} else {
  note("Документ не проведено: проводок закриття немає (місяць відкрито для змін).")
}

#keep({
  if present(d.words) {
    amount-words(d.words, label: "Разом сума проводок")
  }
  signatures(d.signatures, columns: 2)
})
