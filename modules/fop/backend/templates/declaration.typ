// fop_declaration_form — «Податкова декларація платника єдиного податку»
// (report fop_declaration_preview). Бланк — наказ Мінфіну від 19.06.2015 № 578 у ред. наказу
// від 31.01.2025 № 57: службова частина (рядки 1–10), розрахунок податкових зобов'язань за
// рядками, військовий збір, додаток 1 (ЄСВ), підпис платника. Порожні рядки — порожні.
// Data: mod_fop::forms::DeclarationForm. Blocks: /lib.typ.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#form-ref(d.formRef)
#doc-title(d.title, subtitle: d.subtitle)
#info(..d.head.map(i => (i.at(0), i.at(1))))
#section(d.kvedsTitle)
#data-table(d.kveds)
#if present(d.advances) [
  #section("Розділи II, III: щомісячні авансові внески єдиного податку за кварталами, грн")
  #data-table(d.advances)
]
#section("Розрахунок податкових зобов'язань")
#data-table(d.lines)
#if present(d.months) [
  #section("Рядок 22: місяці, за які нараховано військовий збір")
  #data-table(d.months)
]
#if present(d.annexNote) [
  #section("Додаток 1. Відомості про суми нарахованого доходу застрахованих осіб та суми нарахованого єдиного внеску")
  #note(d.annexNote)
]
#if present(d.annex) [
  #section("Додаток 1. Відомості про суми нарахованого доходу застрахованих осіб та суми нарахованого єдиного внеску")
  #info(..d.annexHead.map(i => (i.at(0), i.at(1))))
  #section("9. Визначення сум нарахованого доходу застрахованих осіб та суми нарахованого єдиного внеску")
  #data-table(d.annex)
]
#keep({
  v(6pt)
  info(..d.footer.map(i => (i.at(0), i.at(1))))
  note(d.note)
  signatures(d.signatures, columns: 1)
})
