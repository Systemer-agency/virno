// A line form of the financial statements: balance sheet (форми № 1, 1-м, 1-мс — the table of
// the assets and the table of the equity and liabilities), income statement (№ 2, 2-м, 2-мс),
// cash flow statement (№ 3, 3-н) — the lines with their codes and the presented values of the
// columns numbered under the header.
// Data: mod_closing::statements::forms::line_form_data. Blocks: /lib.typ, /statements.typ.
#import "/lib.typ": *
#import "/statements.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#fs-header(d.header)
#fs-title(d.set, d.title, d.period, d.formCode, d.dkud)

#for (i, t) in d.tables.enumerate() {
  if i > 0 { v(6pt) }
  data-table(t)
}

#keep({
  for n in d.notes { note(n) }
  fs-signatures(d.signatures)
})
