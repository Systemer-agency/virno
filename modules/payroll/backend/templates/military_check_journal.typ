// military_check_journal — «Журнал обліку результатів перевірки стану військового обліку
// призовників, військовозобов'язаних та резервістів, звіряння їх облікових даних з даними ТЦК»
// (додаток 9 Порядку № 1487, 5 columns of the text of the Порядок), from the report
// `hr_military_check_journal` or one document `military_reconciliation`, landscape.
// Data: mod_payroll::forms::personnel::f5::MilitaryCheckJournalPrint. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#align(center, block(above: 2mm, below: 4mm, {
  text(size: 12pt, weight: "bold", "ЖУРНАЛ")
  linebreak()
  text(size: 10pt, weight: "bold", "обліку результатів перевірки стану військового обліку призовників, військовозобов'язаних та резервістів, звіряння їх облікових даних з даними районних (міських) територіальних центрів комплектування та соціальної підтримки (органів СБУ, відповідних підрозділів розвідувальних органів)")
  linebreak()
  text(weight: "bold", val(d.org, "name"))
  linebreak()
  d.caption
  linebreak()
  text(size: small-size + 0.5pt, fill: caption-fill, d.subtitle)
}))

#data-table(d.rows)
