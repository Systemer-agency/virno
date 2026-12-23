// profit_tax_print — «Декларація з податку на прибуток», the printed view of the profit tax
// return (report profit_tax_declaration).
// Source of the structure: податкова декларація з податку на прибуток підприємств, J0100130
// (наказ Мінфіну від 20.10.2015 № 897 у ред. наказу від 20.02.2023 № 101).
// Data: mod_closing::forms::ProfitTaxPrint. Blocks: /lib.typ, /closing.typ.
#import "/lib.typ": *
#import "/closing.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#form-ref(("Форма J0100130", "Наказ Мінфіну від 20.10.2015 № 897", "у редакції наказу від 20.02.2023 № 101", "зі змінами наказів № 186, № 249"))
#doc-title(d.title, subtitle: d.subtitle)
#note(d.remark)
#declaration-head(d.head)

#section("Основна частина")
#data-table(d.main)

#if present(d.ri) {
  section("Додаток РІ «Різниці»")
  data-table(d.ri)
}

#if present(d.am) {
  section("Додаток АМ «Інформація щодо нарахованої амортизації» (рядок 1.2.1 АМ додатка РІ)")
  data-table(d.am)
}

#if present(d.dia) {
  section("Додаток ДІЯ до рядка 06.3 ДІЯ «Розрахунок податку на операції резидента Дія Сіті – платника податку на особливих умовах»")
  data-table(d.dia)
}

#keep({
  if present(d.reference) {
    section("Довідково")
    reference-table(d.reference)
  }
  amount-words(d.words, label: "Податок на прибуток за звітний (податковий) період (рядок 17)")
  if present(d.notes) {
    section("Примітки")
    for n in d.notes { block(above: 3pt, below: 0pt, text(size: 8pt, "– " + n)) }
  }
  block(above: 10pt, [Дата заповнення: #d.filled])
  head-signatures(d.signatures)
})
