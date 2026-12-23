// How the values of a trace and a reference to a norm read: numbers by
// unit, the act and the article of a norm with its edition.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/trace.dart';
import 'package:oblik/core/ui/ds/ds.dart';

String _plain(String text) => text.replaceAll('\u00A0', ' ');

String _value(
  TraceUnit? unit,
  String value, {
  bool withUnit = true,
  bool full = false,
}) => _plain(
  TraceFormat.value(
    TraceValue(unit: unit, value: value),
    unit: withUnit,
    full: full,
  ),
);

void main() {
  group('values', () {
    test('amounts: two digits; an unrounded one shows up to six and «…»', () {
      expect(_value(TraceUnit.money, '4500.00'), '4 500,00');
      expect(_value(TraceUnit.money, '1234567.5'), '1 234 567,50');
      expect(_value(TraceUnit.money, '-50.00'), '-50,00');
      expect(_value(TraceUnit.moneyExact, '510.4800'), '510,48');
      expect(_value(TraceUnit.moneyExact, '15000'), '15 000,00');
      expect(_value(TraceUnit.moneyExact, '113.152'), '113,152');
      expect(
        _value(TraceUnit.moneyExact, '657.5342465753424657534246575'),
        '657,534246…',
      );
      // Cut, not rounded: the digits shown are digits of the number.
      expect(
        _value(TraceUnit.moneyExact, '2301.369863013698630136986301'),
        '2 301,369863…',
      );
      expect(
        _value(
          TraceUnit.moneyExact,
          '657.5342465753424657534246575',
          full: true,
        ),
        '657,5342465753424657534246575',
      );
    });

    test('an amount in a currency has its code; a rate is its number', () {
      String v(
        TraceUnit? unit,
        String value, {
        String? currency,
        bool uah = false,
      }) => _plain(
        TraceFormat.value(
          TraceValue(unit: unit, value: value, currency: currency),
          uah: uah,
        ),
      );
      expect(v(TraceUnit.money, '1200.00', currency: 'USD'), '1 200,00 USD');
      expect(
        v(TraceUnit.moneyExact, '4125.0000', currency: 'EUR'),
        '4 125,00 EUR',
      );
      expect(v(TraceUnit.fxRate, '41.25', currency: 'USD'), '41,25');
      // In a formula with a currency, hryvnia amounts say «грн»; otherwise they
      // have no unit.
      expect(v(TraceUnit.money, '4125.00', uah: true), '4 125,00 грн');
      expect(v(TraceUnit.money, '4125.00'), '4 125,00');
      final parsed = TraceValue.fromJson({
        'unit': 'FX_RATE',
        'value': '41.25',
        'currency': 'USD',
      });
      expect(parsed.unit, TraceUnit.fxRate);
      expect(parsed.currency, 'USD');
      expect(
        TraceValue.fromJson({'unit': 'MONEY', 'value': '1.00'}).currency,
        isNull,
      );
    });

    test('a share is a percentage; hundredths keep their digits', () {
      expect(_value(TraceUnit.rate, '0.18'), '18 %');
      expect(_value(TraceUnit.rate, '0.05'), '5 %');
      expect(_value(TraceUnit.rate, '0.20'), '20 %');
      expect(_value(TraceUnit.rate, '0.0841'), '8,41 %');
      expect(_value(TraceUnit.rate, '0.015', withUnit: false), '1,5 %');
      expect(_value(TraceUnit.percent, '70'), '70 %');
      expect(_value(TraceUnit.percent, '3.4'), '3,4 %');
      expect(_value(TraceUnit.percent, '101.0'), '101,0 %');
      expect(_value(TraceUnit.percent, '101.0', withUnit: false), '101,0');
    });

    test('days, hours, months, counts, coefficients, quantities', () {
      expect(_value(TraceUnit.days, '15'), '15 дн.');
      expect(_value(TraceUnit.days, '365', withUnit: false), '365');
      expect(_value(TraceUnit.hours, '7.5'), '7,5 год');
      expect(_value(TraceUnit.months, '12'), '12 міс.');
      expect(_value(TraceUnit.count, '3'), '3');
      expect(_value(TraceUnit.coef, '20'), '20');
      expect(_value(TraceUnit.qty, '1250.500'), '1 250,500');
      // A share of time, 11 / 42, shows six digits and «…», like an unrounded
      // amount, not 28 digits.
      expect(
        _value(TraceUnit.coef, '0.2619047619047619047619047619'),
        '0,261904…',
      );
      expect(
        _value(TraceUnit.coef, '0.2619047619047619047619047619', full: true),
        '0,2619047619047619047619047619',
      );
      expect(_value(TraceUnit.rate, '0.3333333333'), '33,333333… %');
    });

    test('dates and months; what is not a number is shown as sent', () {
      expect(_value(TraceUnit.date, '2026-03-31'), '31.03.2026');
      expect(_value(TraceUnit.period, '2026-03'), '03.2026');
      expect(_value(null, 'П-001'), 'П-001');
      expect(_value(null, '7'), '7');
      expect(_value(TraceUnit.text, '7'), '7');
      expect(_value(TraceUnit.money, 'n/a'), 'n/a');
      expect(_value(TraceUnit.money, ''), '');
    });

    test('numeric columns are all but dates, months and unknown units', () {
      expect(TraceFormat.isNumeric(TraceUnit.money), isTrue);
      expect(TraceFormat.isNumeric(TraceUnit.days), isTrue);
      expect(TraceFormat.isNumeric(TraceUnit.period), isFalse);
      expect(TraceFormat.isNumeric(TraceUnit.date), isFalse);
      expect(TraceFormat.isNumeric(TraceUnit.text), isFalse);
      expect(TraceFormat.isNumeric(null), isFalse);
    });
  });

  group('norms', () {
    test('a norm: the act and the article, the edition, what is copied', () {
      const verified = NormRef(
        act: 'ПКУ',
        article: 'п. 167.1',
        redaction: '2026-11-01',
        verified: true,
      );
      expect(NormFormat.norm(verified), 'ПКУ п. 167.1');
      expect(NormFormat.redaction(verified), 'редакція від 01.11.2026');
      expect(
        NormFormat.normToCopy(verified),
        'ПКУ п. 167.1, редакція від 01.11.2026',
      );
      const whole = NormRef(act: 'Закон № 4015-IX');
      expect(NormFormat.norm(whole), 'Закон № 4015-IX');
      expect(NormFormat.redaction(whole), isEmpty);
      expect(NormFormat.normToCopy(whole), 'Закон № 4015-IX');
    });
  });
}
