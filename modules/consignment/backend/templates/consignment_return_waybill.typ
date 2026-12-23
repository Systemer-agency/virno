// consignment_return_waybill — a print form of the module «Комісія і переробка».
// Data: mod_consignment::print::common::Form. Blocks: /consignment.typ, /lib.typ.
#import "/consignment.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)
#consignment-form(d)
