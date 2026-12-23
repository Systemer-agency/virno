// Report forms of the retail module: «Товарний звіт» and «Бухгалтерська довідка» with the
// calculation of the average trade markup percentage (П(С)БО 9 «Запаси», п. 22).
// Data: mod_retail::forms (Rust). Blocks: /lib.typ, /retail.typ.
#import "/retail.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#retail-head(d.org)
#doc-title(d.title, number: d.at("number", default: none), date: d.at("date", default: none), subtitle: d.at("subtitle", default: none))

#info(..d.info.map(i => (i.at(0), i.at(1))))
#statement(d.at("statement", default: none))

#for s in d.sections {
  if present(s.at("title", default: none)) { section(s.title) }
  data-table(s.table)
  if present(s.at("note", default: none)) { note(s.note) }
}

#keep({
  statement(d.at("closingStatement", default: none))
  signatures(d.signatures, columns: d.at("columns", default: 2))
})
