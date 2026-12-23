// hire_order — «Наказ (розпорядження) про прийняття на роботу», типова форма № П-1
// (наказ Держкомстату України від 05.12.2008 № 489). Document `hire`. The lines «Умови
// прийняття», «Графік роботи» and the personnel number.
// Data: mod_payroll::forms::HireOrder. Blocks: /lib.typ, /payroll.typ.
#import "/lib.typ": *
#import "/payroll.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)

#official-head(d.org, d.formRef)
#order-title("про прийняття на роботу", d.number, d.date)

#labeled([*Прийняти на роботу* з], d.startDate)
#labeled([по], d.endDate, caption: "заповнюється у разі строкового трудового договору (контракту)")
#v(2mm)
#employee-lines(d.employee, department: d.division)
#labeled([РНОКПП (реєстраційний номер облікової картки платника податків)], d.rnokpp)
#labeled([Умови прийняття на роботу], d.conditions, caption: "основне місце роботи, сумісництво; строковий договір, на час відсутності основного працівника тощо")
#labeled([Умови роботи], d.employment, caption: "повна, неповна зайнятість; тривалість робочого тижня")
#labeled([Графік роботи], d.schedule)
#labeled([Тривалість випробування], d.probation, caption: "кількість місяців (днів); без випробування")
#labeled([з окладом (тарифною ставкою)], text(weight: "bold", d.salary))
#labeled([Підстава], d.basis, caption: "заява працівника, трудовий договір (контракт) тощо")

#order-signs(d.head)
