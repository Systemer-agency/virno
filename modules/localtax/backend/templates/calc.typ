// Розрахунок екологічного податку / рентної плати за воду (mod-localtax, print.rs): первинний
// документ із реквізитами ст. 9 Закону № 996-XIV — назва, дата, підприємство, зміст і обсяг
// операції з одиницями виміру, посади й підписи відповідальних осіб.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)
#info(..d.info.map(i => (i.at(0), i.at(1))))
#data-table(d.lines)
#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Сума податку")
  if present(d.notes) {
    for n in d.notes { note(n) }
  }
  section("Бухгалтерські проводки")
  data-table(d.entries)
  signatures(d.signatures, columns: 2)
})
