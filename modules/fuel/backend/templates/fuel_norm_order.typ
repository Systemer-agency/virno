// fuel_norm_order — «Норми витрат палива транспортних засобів», додаток до наказу підприємства
// (МР ДП «ДержавтотрансНДІпроект», ред. 1 від 17.11.2023, п. 3.5.8). Data: mod_fuel::forms::NormOrderForm.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, subtitle: d.subtitle)

#info(("Підстава", d.basis))

#section("Норми")
#data-table(d.norms)

#if present(d.coefficients) {
  section("Коригувальні коефіцієнти")
  data-table(d.coefficients)
}

#note(d.note)

#keep(signatures(d.signatures, columns: 1))
