// asset_card — «Інвентарна картка обліку основних засобів», типова форма № ОЗ-6
// (за зразком типової; наказ Мінстату № 352 не чинний, наказ № 266), the report asset_card; for an intangible asset
// типова форма № НА-2 (наказ Міністерства фінансів України від 22.11.2004 № 732).
// Data: mod_assets::forms::InventoryCard. Blocks: /lib.typ, /assets.typ.
#import "/assets.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#form-ref(d.formRef)
#org-line(d.org)
#doc-title(d.title, subtitle: d.subtitle)
#if present(d.opened) [Дата відкриття картки: #d.opened]

#section("1. Відомості про об'єкт")
#kv-table(d.object.map(r => (r.at(0), r.at(1))))

#section(d.useTitle)
#kv-table(d.use.map(r => (r.at(0), r.at(1))))

#grid(
  columns: (1fr, 1fr),
  column-gutter: 5mm,
  {
    section("3. Амортизація (бухгалтерський облік)")
    kv-table(d.depreciation.map(r => (r.at(0), r.at(1))), label-width: 45mm)
  },
  {
    section("4. Амортизація (податковий облік)")
    kv-table(d.tax.map(r => (r.at(0), r.at(1))), label-width: 45mm)
  },
)

#keep({
  section("5. " + d.valuesTitle)
  data-table(d.values)
})

#section("6. Рух об'єкта (введення, амортизація, переведення, вибуття)")
#if d.movesCount > 0 {
  data-table(d.moves)
} else {
  note("Операцій з об'єктом на дату картки немає.")
}

#if present(d.disposal) {
  keep({
    section("7. Вибуття об'єкта")
    kv-table(d.disposal.map(r => (r.at(0), r.at(1))))
  })
}

#signatures(d.signatures, columns: 2)
