// The parts of a trace that the program shows itself: a value in the server's
// canonical form, a table the calculation summed (the breakdown of a closing
// step), a reference to a norm (an option of the accounting policy). The parser
// is lenient: an unknown unit is `null` with the wire text kept, and a missing
// list is empty.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/models/trace.dart';

void main() {
  group('values', () {
    test('a number is compared as a number, a date as text', () {
      const exact = TraceValue(unit: TraceUnit.moneyExact, value: '510.4800');
      const money = TraceValue(unit: TraceUnit.money, value: '510.48');
      expect(exact.sameNumber(money), isTrue);
      expect(
        exact.sameNumber(
          const TraceValue(unit: TraceUnit.money, value: '510.49'),
        ),
        isFalse,
      );
      expect(money.decimal, Decimal.parse('510.48'));
      const date = TraceValue(unit: TraceUnit.date, value: '2026-03-31');
      expect(date.decimal, isNull);
      expect(date.sameNumber(date), isTrue);
      expect(TraceValue.fromJson('12345.67').value, '12345.67');
      expect(TraceValue.fromJson(null).isEmpty, isTrue);
      expect(TraceValue.fromJson({'unit': 'DAYS', 'value': 5}).value, '5');
    });
  });

  group('a table', () {
    test('columns with units, rows, totals; a cut table says so', () {
      final t = TraceTable.fromJson({
        'code': 'months',
        'label': 'Місяці розрахункового періоду',
        'columns': [
          {'key': 'month', 'label': 'Місяць', 'unit': 'PERIOD'},
          {'key': 'income', 'label': 'Заробіток', 'unit': 'MONEY'},
          {'key': 'note', 'label': 'Примітка', 'unit': 'SOMETHING_NEW'},
        ],
        'rows': [
          ['2026-01', '12000.00', null],
          ['2026-02', '11000.00', 'лікарняний'],
        ],
        'totals': {'income': '23000.00', 'month': null},
        'truncated': true,
        'rowCount': 12,
      });
      expect(t.code, 'months');
      expect(
        [for (final c in t.columns) c.unit],
        [TraceUnit.period, TraceUnit.money, null],
      );
      expect(t.cell(1, 1)!.sameNumber(TraceValue.fromJson('11000')), isTrue);
      expect(t.cell(0, 2), isNull);
      expect(t.cell(5, 0), isNull);
      expect(t.total('income')!.value, '23000.00');
      expect(t.total('month'), isNull);
      expect(t.column('nothing'), isNull);
      expect((t.truncated, t.rowCount), (true, 12));
    });

    test('an empty answer is an empty table', () {
      final t = TraceTable.fromJson({});
      expect(t.code, isEmpty);
      expect(t.columns, isEmpty);
      expect(t.rows, isEmpty);
      expect(t.totals, isEmpty);
      expect((t.truncated, t.rowCount), (false, null));
    });
  });

  group('a norm', () {
    test('the act, the article, the edition, the address and what it is '
        'about', () {
      final n = NormRef.fromJson({
        'act': 'ПКУ',
        'article': 'п. 169.1',
        'redaction': '2026-11-01',
        'verified': true,
        'url': 'https://zakon.rada.gov.ua/laws/show/2755-17',
      });
      expect(
        (n.act, n.article, n.redaction, n.verified),
        ('ПКУ', 'п. 169.1', '2026-11-01', true),
      );
      expect(n.opens, isTrue);
      expect(n.sameAs(const NormRef(act: 'ПКУ', article: 'п. 169.1')), isTrue);
      final bare = NormRef.fromJson({'act': 'Закон № 4015-IX', 'url': ''});
      // The open build does not say whether a norm was checked.
      expect((bare.article, bare.opens, bare.verified), ('', false, null));
    });
  });
}
