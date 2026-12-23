// service_wip_list — «Інвентаризаційний опис незавершених послуг» of the document
// closing.service_wip_count (НП(С)БО 9 п. 6; Положення № 879 розд. III п. 4.6).
// Data: mod_closing::documents::service_wip_count::print::service_wip_list. Blocks: /lib.typ
//.
#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#org-line(d.org)
#doc-title(d.title, number: d.number, date: d.date)
#info(..d.info.map(i => (i.at(0), i.at(1))))

#section("Незавершені послуги за об'єктами витрат")
#data-table(d.services)

#keep({
  amount-words(d.words, label: "Разом незавершене виробництво")
  note(d.note)
  signatures(d.signatures, columns: 2)
})
