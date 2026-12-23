// finance_interest_statement_print — «Довідка-розрахунок відсотків» of the report
// finance_interest_statement: the primary document of the interest accrual (951/732;
// requisites of ст. 9 Закону № 996-XIV).
// Data: mod_finance::forms::InterestStatementPrint. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, subtitle: d.subtitle)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("Розрахунок")
#data-table(d.rows)

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Нараховано відсотків")
  note(d.note)
  signatures(d.signatures, columns: 2)
})
