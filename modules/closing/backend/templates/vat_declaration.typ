// vat_declaration_print — «Декларація з ПДВ», the printed view of the VAT return
// (report vat_declaration).
// Source of the structure: податкова декларація з податку на додану вартість, J0200126 (наказ
// Мінфіну від 28.01.2016 № 21 у ред. наказу від 09.08.2024 № 400).
// Data: mod_closing::forms::VatDeclarationPrint. Blocks: /lib.typ, /closing.typ.
#import "/lib.typ": *
#import "/closing.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#form-ref(("Форма J0200126", "Наказ Мінфіну від 28.01.2016 № 21", "у редакції наказу від 09.08.2024 № 400"))
#doc-title(d.title, subtitle: d.subtitle)
#note(d.remark)
#declaration-head(d.head)

#for s in d.sections {
  section(s.title)
  data-table(s.table)
}

#keep({
  totals(..d.summary.map(t => (t.at(0), t.at(1))))
  amount-words(d.words, label: "Сума податку, що підлягає сплаті до бюджету")
  if present(d.notes) {
    section("Примітки")
    for n in d.notes { block(above: 3pt, below: 0pt, text(size: 8pt, "– " + n)) }
  }
  block(above: 10pt, [Дата заповнення: #d.filled])
  head-signatures(d.signatures)
})
