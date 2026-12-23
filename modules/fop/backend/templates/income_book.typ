// fop_income_book_form — «Книга обліку доходів» (report fop_income_book).
// Пп. 296.1.1 ПКУ (у ред. Закону № 786-IX): облік доходів у довільній формі шляхом помісячного
// відображення; колонки — за зразком колишньої форми наказу Мінфіну від 19.06.2015 № 579.
// Data: mod_fop::forms::IncomeBookForm. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#doc-title(d.title, subtitle: d.subtitle)
#info(..d.info.map(i => (i.at(0), i.at(1))))
#v(4pt)
#data-table(d.lines)
#keep({
  v(6pt)
  note(d.note)
  signatures(d.signatures, columns: 1)
})
