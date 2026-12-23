// The rule for foreign currency amounts in every table: «Валюта → Сума у валюті
// → Сума, грн» by `currencyOf`, blank in the hryvnia rows.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/currency.dart';
import 'package:oblik/core/ui/column_policy.dart';

void main() {
  // The code of the national currency the server names (`meta.model`
  // `nationalCurrency`), installed as reading the model installs it.
  setUpAll(() => installNationalCurrency('UAH'));

  test('an amount in a currency follows its currency code column', () {
    // The register `cash` declares «Сума, грн» before «Сума у валюті рахунку».
    final order = ColumnPolicy.order(const [
      PolicyColumn('kind', holdsCurrencyCode: true),
      PolicyColumn('account'),
      PolicyColumn('currency', holdsCurrencyCode: true),
      PolicyColumn('amount', isAmount: true),
      PolicyColumn('curAmount', currencyOf: 'currency', isAmount: true),
    ]);
    expect(order, ['kind', 'account', 'currency', 'curAmount', 'amount']);
  });

  test('several amounts of one currency keep their order after it', () {
    final order = ColumnPolicy.order(const [
      PolicyColumn('currency', holdsCurrencyCode: true),
      PolicyColumn('amount', isAmount: true),
      PolicyColumn('curDr', currencyOf: 'currency', isAmount: true),
      PolicyColumn('curCr', currencyOf: 'currency', isAmount: true),
    ]);
    expect(order, ['currency', 'curDr', 'curCr', 'amount']);
  });

  test('a currency of an object gets its own «Валюта» before the hryvnia', () {
    // `settlements`: the currency is the contract currency
    final order = ColumnPolicy.order(const [
      PolicyColumn('counterparty'),
      PolicyColumn('contract'),
      PolicyColumn('side', holdsCurrencyCode: true),
      PolicyColumn('amount', isAmount: true),
      PolicyColumn('curAmount', currencyOf: 'contract', isAmount: true),
      PolicyColumn('vatAmount', isAmount: true),
    ]);
    expect(order, [
      'counterparty',
      'contract',
      'side',
      r'contract$currency',
      'curAmount',
      'amount',
      'vatAmount',
    ]);
    expect(ColumnPolicy.currencyKeyOf('contract'), r'contract$currency');
  });

  test('columns without a currency keep the order of the model', () {
    final order = ColumnPolicy.order(const [
      PolicyColumn('warehouse'),
      PolicyColumn('qty'),
      PolicyColumn('amount', isAmount: true),
    ]);
    expect(order, ['warehouse', 'qty', 'amount']);
  });

  test('the amount in a currency is blank for the hryvnia and no currency', () {
    expect(ColumnPolicy.showsCurrencyAmount('USD'), isTrue);
    expect(ColumnPolicy.showsCurrencyAmount('UAH'), isFalse);
    expect(ColumnPolicy.showsCurrencyAmount(null), isFalse);
    expect(ColumnPolicy.showsCurrencyAmount(' '), isFalse);
    final cash = {'currency': 'USD', 'curAmount': '100.00'};
    expect(
      ColumnPolicy.currencyIn(cash, 'currency', holdsCurrencyCode: true),
      'USD',
    );
    final settlement = {'contract': 'c-1', r'contract$currency': 'EUR'};
    expect(
      ColumnPolicy.currencyIn(settlement, 'contract', holdsCurrencyCode: false),
      'EUR',
    );
    expect(
      ColumnPolicy.currencyIn(
        {'contract': 'c-2'},
        'contract',
        holdsCurrencyCode: false,
      ),
      isNull,
    );
  });
}
