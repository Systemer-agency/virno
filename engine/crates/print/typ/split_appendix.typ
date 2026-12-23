// split_appendix — «Розподіл рядків»: додаток до документа з рядками, розподіленими дією
// «Розподілити рядок» (Закон № 996-XIV ст. 9 ч. 2: зміст і обсяг операції — частини, частки
// чи значення бази й назва вимірника, суми). Data: print::split::SplitAppendix.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(("Документ", d.document))

#for r in d.rows {
  section(r.heading)
  info(("Частки", r.basis))
  data-table(r.table)
}

#keep({
  signatures(d.signatures, columns: 2)
})
