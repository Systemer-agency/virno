// accounting_note — «Бухгалтерська довідка» (ручна операція, введення залишків).
// Data: print::generic::AccountingNote.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(("Операція", d.operation), ("Зміст операції", d.content))

#if present(d.entries) {
  data-table(d.entries)
} else {
  note("Проводок немає: документ не містить заповнених рядків.")
}

#keep({
  amount-words(d.words, label: "Сума проводок")
  signatures(d.signatures, columns: 2)
})
