// A file of the client for the tests of compression (crates/server/src/web.rs): longer than
// compress::MIN_BYTES, with its compressed copies app.js.br and app.js.gz made by
// the release script `compress-web.js` next to it.
const rows = [
  { code: 'opening_balance', label: 'Введення залишків', plural: 'Введення залишків' },
  { code: 'sales_invoice', label: 'Видаткова накладна', plural: 'Видаткові накладні' },
  { code: 'purchase_invoice', label: 'Прибуткова накладна', plural: 'Прибуткові накладні' },
  { code: 'cash_receipt', label: 'Прибутковий касовий ордер', plural: 'Прибуткові касові ордери' },
  { code: 'cash_payment', label: 'Видатковий касовий ордер', plural: 'Видаткові касові ордери' },
  { code: 'bank_receipt', label: 'Надходження на рахунок', plural: 'Надходження на рахунок' },
  { code: 'bank_payment', label: 'Списання з рахунку', plural: 'Списання з рахунку' },
  { code: 'tax_invoice', label: 'Податкова накладна', plural: 'Податкові накладні' },
  { code: 'payroll', label: 'Нарахування зарплати', plural: 'Нарахування зарплати' },
  { code: 'vacation', label: 'Відпустка', plural: 'Відпустки' },
  { code: 'sick_leave', label: 'Лікарняний', plural: 'Лікарняні' },
  { code: 'asset_receipt', label: 'Введення в експлуатацію', plural: 'Введення в експлуатацію' },
  { code: 'asset_disposal', label: 'Списання основного засобу', plural: 'Списання основних засобів' },
  { code: 'inventory_count', label: 'Інвентаризація', plural: 'Інвентаризації' },
  { code: 'write_off', label: 'Списання товарів', plural: 'Списання товарів' },
  { code: 'transfer', label: 'Переміщення товарів', plural: 'Переміщення товарів' },
  { code: 'production', label: 'Виробництво', plural: 'Виробництво' },
  { code: 'retail_report', label: 'Звіт про роздрібні продажі', plural: 'Звіти про роздрібні продажі' },
  { code: 'advance_report', label: 'Авансовий звіт', plural: 'Авансові звіти' },
  { code: 'month_closing', label: 'Закриття місяця', plural: 'Закриття місяця' },
];

function labelOf(code) {
  for (const row of rows) {
    if (row.code === code) return row.label;
  }
  return code;
}

function pluralOf(code) {
  for (const row of rows) {
    if (row.code === code) return row.plural;
  }
  return code;
}

function table() {
  return rows.map((row) => `${row.code}\t${row.label}\t${row.plural}`).join('\n');
}

export { rows, labelOf, pluralOf, table };
