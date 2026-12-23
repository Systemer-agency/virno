// lease_present_value — «Розрахунок теперішньої вартості орендних платежів» of the document
// lease_recognition (НП(С)БО 14 розд. II п. 1 in the edition of наказ Мінфіну № 468;
// requisites of ст. 9 Закону № 996-XIV).
// Data: mod_finance::forms::LeasePresentValue. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#if present(d.rows) [
  #section("Дисконтування мінімальних орендних платежів")
  #data-table(d.rows)
]

#keep({
  totals(..d.totals.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: d.wordsLabel)
  note(d.note)
  signatures(d.signatures, columns: 2)
})
