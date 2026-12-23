//! Print forms of the module:
//!
//! | code | form | target |
//! |---|---|---|
//! | `retail.opening_list` | Відомість залишків товарів у магазині | `retail.opening` (default) |
//! | `retail.revaluation_act` | Акт переоцінки товарів | `retail.price_setting` (default) |
//! | `retail.transfer_waybill` | Накладна на внутрішнє переміщення (передача в магазин) | `retail.transfer_in` (default) |
//! | `retail.return_waybill` | Накладна на внутрішнє переміщення (повернення з магазину) | `retail.transfer_out` (default) |
//! | `retail.sales_report_form` | Звіт про роздрібні продажі | `retail.sales_report` (default) |
//! | `retail.cash_receipt_order` | Касовий ордер на виручку або повернення: КО-1 на чисту готівкову виручку, КО-2 — коли повернень готівкою більше, ніж продажів | `retail.sales_report` |
//! | `retail.inventory_list` | Інвентаризаційний опис товарів у цінах продажу | `retail.inventory` (default) |
//! | `retail.count_comparison` | Звіряльна відомість результатів інвентаризації | `retail.inventory` |
//! | `retail.writeoff_act` | Акт про списання товарів (нестача, природний убуток) | `retail.writeoff` (default) |
//! | `retail.surplus_act` | Акт оприбуткування лишків товарів | `retail.surplus` (default) |
//! | `retail.goods_report_form` | Товарний звіт | report `retail.goods_report` |
//! | `retail.markup_note` | Бухгалтерська довідка: розрахунок середнього відсотка торгової націнки | report `retail.markup_calc` |
//!
//! The forms of the store's own primary documents carry the mandatory details required by Art. 9 of
//! Law № 996-XIV «Про бухгалтерський облік та фінансову звітність в Україні» and by Положення про
//! документальне забезпечення записів у бухгалтерському обліку (наказ Мінфіну від 24.05.1995 № 88):
//! the title, the date and number, the organization, the content and the measure of the operation,
//! and the positions and names of the persons responsible with places to sign. The count forms
//! follow Положення про інвентаризацію активів та зобов'язань (наказ Мінфіну від 02.09.2014 № 879):
//! the commission signs, the materially responsible person signs the written statements, and the
//! list ends with the number of its lines and the value in words. The cash orders are the standard
//! forms № КО-1 and № КО-2 (додатки 2 і 3 до Положення НБУ № 148).
//!
//! Each form lives in the folder of its document (`documents/<code>/print/<form>.rs`) or report
//! (`reports/<code>/print/<form>.rs`) and is registered by it; [`common`] holds only what several
//! forms share.

pub(crate) mod common;
