// bank_register — «Реєстр на зарахування коштів на картрахунки працівників» of a salary payment
// through the bank (document `salary_payment`): the organization with its ЄДРПОУ, its
// account and bank, the contract of the salary project, a line per employee — ПІБ, РНОКПП, the
// card account (IBAN), the sum — the total, the signatures of the organization and of the bank
// (ст. 9 Закону 996-XIV). Data: mod_payroll::…::print::bank_register. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date, subtitle: d.subtitle)
#info(
  ("Рахунок підприємства", d.account),
  ("Банк", d.bank),
  ("Договір зарплатного проєкту", d.contract),
  ("Підстава", d.basedOn),
)

#data-table(d.lines)
#note(d.missing)

#keep({
  totals(("Усього за реєстром", d.total))
  [Кількість працівників: #d.count]
  amount-words(d.words, label: "Сума словами")
  if present(d.comment) { info(("Коментар", d.comment)) }
  signatures(d.signatures, columns: 2)
})
