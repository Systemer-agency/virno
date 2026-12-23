// generic_document — «Документ (загальна форма)»: any document by its metadata.
// Data: print::generic::GenericDocument.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, number: d.number, date: d.date)
#parties(..d.parties.map(p => (p.at(0), p.at(1))))
#info(..d.fields.map(f => (f.at(0), f.at(1))))

#for t in d.tables {
  section(t.label)
  data-table(t.table)
}

#if present(d.comment) {
  info(("Коментар", d.comment))
}

#keep({
  if present(d.totals) {
    totals(..d.totals.map(t => (t.at(0), t.at(1))))
  }
  if present(d.words) {
    let label = d.at("wordsLabel", default: none)
    if present(label) {
      amount-words(d.words, label: label, vat: d.vatWords)
    } else {
      amount-words(d.words, vat: d.vatWords)
    }
  }
  signatures(d.signatures, columns: 2)
})

#if present(d.entries) {
  section(d.entriesTitle)
  data-table(d.entries)
}
