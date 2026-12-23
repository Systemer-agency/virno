// Noun agreement with a number (lib/core/format/plural.dart): the same rule as
// the server's kernel::words.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/plural.dart';

void main() {
  String months(int n) =>
      counted(n, 'закритий місяць', 'закриті місяці', 'закритих місяців');

  test('the form follows the last digits of the number', () {
    const cases = {
      0: '0 закритих місяців',
      1: '1 закритий місяць',
      2: '2 закриті місяці',
      5: '5 закритих місяців',
      11: '11 закритих місяців',
      12: '12 закритих місяців',
      14: '14 закритих місяців',
      21: '21 закритий місяць',
      22: '22 закриті місяці',
      25: '25 закритих місяців',
      101: '101 закритий місяць',
      111: '111 закритих місяців',
    };
    cases.forEach((n, want) => expect(months(n), want, reason: '$n'));
  });

  test('pluralForm gives the noun alone', () {
    expect(pluralForm(3, 'метод', 'методи', 'методів'), 'методи');
    expect(pluralForm(113, 'метод', 'методи', 'методів'), 'методів');
  });
}
