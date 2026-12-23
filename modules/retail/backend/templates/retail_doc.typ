// The documents of the retail module (own forms of primary documents, Art. 9 of Law 996-XIV and
// Положення про документальне забезпечення записів у бухгалтерському обліку, наказ Мінфіну від
// 24.05.1995 № 88): the head with the organization (and «ЗАТВЕРДЖУЮ» for acts), the title with
// the number and date, the details, the tables, the totals in figures and words, signatures.
// Data: mod_retail::forms (Rust). Blocks: /lib.typ, /retail.typ.
#import "/retail.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#if present(val(d, "formRef")) { form-ref(d.formRef) }
#retail-head(d.org, approval: d.at("approval", default: none))
#doc-title(d.title, number: d.number, date: d.date, subtitle: d.at("subtitle", default: none))

#info(..d.info.map(i => (i.at(0), i.at(1))))

#statement(d.at("statement", default: none))

#for s in d.sections {
  if present(s.at("title", default: none)) { section(s.title) }
  if present(s.at("groups", default: none)) { grouped-table(s.table, s.groups) } else { data-table(s.table) }
  if present(s.at("totals", default: none)) { totals(..s.totals.map(t => (t.at(0), t.at(1)))) }
  if present(s.at("note", default: none)) { note(s.note) }
}

#keep({
  if present(d.at("words", default: none)) {
    amount-words(d.words, label: d.at("wordsLabel", default: "Усього на суму"), vat: d.at("vatWords", default: none))
  }
  for s in d.at("summaries", default: ()) {
    summary-lines(s.title, s.lines.map(l => (l.at(0), l.at(1))))
  }
  if present(d.at("conclusion", default: none)) { info(("Висновок комісії", d.conclusion)) }
  statement(d.at("closingStatement", default: none))
  signatures(d.signatures, columns: d.at("columns", default: 2))
})
