// The signals of a section as the server writes them (`review.signal.list`):
// the amount of a signal is an API `Amount`, a string with two decimals
// (`"150.00"`), and the client keeps it as the server wrote it.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/sections.dart';

void main() {
  test('the amount of a signal is read as the string of the server', () {
    final signals = SectionSignals.fromJson({
      'signals': [
        {
          'code': 'vat.deadlines',
          'count': 2,
          'text': 'на 150,00 грн',
          'amount': '150.00',
          'currency': 'UAH',
        },
        {'code': 'cash.debts', 'count': 1},
      ],
    });
    expect(signals.values['vat.deadlines']!.amount, '150.00');
    expect(signals.values['vat.deadlines']!.currency, 'UAH');
    expect(signals.values['cash.debts']!.amount, isNull);
  });
}
