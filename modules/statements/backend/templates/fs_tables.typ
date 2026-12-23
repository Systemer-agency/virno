// A table form of the financial statements: statement of changes in equity (форма № 4) and the
// notes (форма № 5) — rows by columns (графи), landscape.
// Data: mod_closing::statements::forms::table_form_data. Blocks: /lib.typ, /statements.typ.
#import "/lib.typ": *
#import "/statements.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#fs-header(d.header)
#fs-title(d.set, d.title, d.period, d.formCode, d.dkud)

#for t in d.tables {
  if t.title != "" {
    block(above: 8pt, below: 4pt, text(weight: "bold", t.title))
  }
  data-table(t.table)
}

#keep({
  for n in d.notes { note(n) }
  fs-signatures(d.signatures)
})
