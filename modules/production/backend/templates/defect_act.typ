// defect_act — «Акт про брак» (defect_act). Data: mod_production::forms::DefectActForm.
// Blocks: /lib.typ. Інструкція № 291, рахунок 24 «Брак у виробництві».
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#act-header(d.org, d.approve)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#if d.hasCost {
  section("Вартість браку за статтями калькуляції")
  data-table(d.cost)
}
#if d.hasWaste {
  section("Матеріали від браку (за ціною можливого використання)")
  data-table(d.waste)
}

#keep({
  totals(..d.summary.map(t => (t.at(0), t.at(1))))
  if d.words != none {
    amount-words(d.words, label: "Чисті втрати", vat: "")
  }
  note(d.note)
  signatures(d.signatures, columns: 2)
})
