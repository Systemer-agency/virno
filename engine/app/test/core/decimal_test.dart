import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/format/decimal_arithmetic.dart';

void main() {
  group('Decimal.parse', () {
    test('wire strings', () {
      expect(Decimal.parse('1234.50').toString(), '1234.50');
      expect(Decimal.parse('-0.5').toString(), '-0.5');
      expect(Decimal.parse('0').toString(), '0');
      expect(Decimal.parse('+7').toString(), '7');
    });

    test('user input with comma and group separators', () {
      expect(Decimal.parse('1 234,5').toString(), '1234.5');
      expect(Decimal.parse('1 234 567,89').toString(), '1234567.89');
      expect(Decimal.parse(',5').toString(), '0.5');
      expect(Decimal.parse('12.').toString(), '12');
    });

    test('rejects garbage', () {
      for (final bad in ['', ' ', 'abc', '1.2.3', '--1', '1e5', '.', '-']) {
        expect(Decimal.tryParse(bad), isNull, reason: bad);
      }
      expect(() => Decimal.parse('x'), throwsFormatException);
    });
  });

  group('rescale rounds half away from zero', () {
    test('positive and negative', () {
      expect(Decimal.parse('2.345').rescale(2).toString(), '2.35');
      expect(Decimal.parse('2.344').rescale(2).toString(), '2.34');
      expect(Decimal.parse('-2.345').rescale(2).toString(), '-2.35');
      expect(Decimal.parse('-2.344').rescale(2).toString(), '-2.34');
      expect(Decimal.parse('0.005').rescale(2).toString(), '0.01');
      expect(Decimal.parse('0.0049').rescale(2).toString(), '0.00');
      expect(Decimal.parse('99.995').rescale(2).toString(), '100.00');
    });

    test('extends scale', () {
      expect(Decimal.parse('12').rescale(3).toString(), '12.000');
      expect(Decimal.parse('1.5').toStringAsFixed(4), '1.5000');
    });
  });

  group('arithmetic', () {
    test('add/subtract align scales', () {
      expect((Decimal.parse('0.1') + Decimal.parse('0.2')).toString(), '0.3');
      expect(
        (Decimal.parse('1200.00') - Decimal.parse('200')).toString(),
        '1000.00',
      );
      expect((Decimal.parse('-5.5') + Decimal.parse('5.50')).isZero, isTrue);
    });

    test('multiply: 2 × 600.0000 = 1200.0000', () {
      final p = Decimal.parse('2.000') * Decimal.parse('600.0000');
      expect(p.toString(), '1200.0000000');
      expect(p.rescale(2).toString(), '1200.00');
    });

    test('moving the point changes the unit, not the digits', () {
      expect(Decimal.parse('1.50').movePoint(2).toString(), '150.00');
      expect(Decimal.parse('62.50').movePoint(-2).toString(), '0.6250');
      expect(Decimal.parse('-3').movePoint(-1).toString(), '-0.3');
      expect(Decimal.parse('7').movePoint(0).toString(), '7');
    });

    test('equality ignores scale, ordering is numeric', () {
      expect(Decimal.parse('1.50'), Decimal.parse('1.5'));
      expect(Decimal.parse('1.50').hashCode, Decimal.parse('1.5').hashCode);
      expect(Decimal.parse('-1') < Decimal.parse('0.001'), isTrue);
      expect(Decimal.parse('10') > Decimal.parse('9.999'), isTrue);
      expect(Decimal.parse('2.000').normalize().toString(), '2');
    });
  });

  group('format (uk_UA)', () {
    test('groups and decimal comma', () {
      expect(
        Decimal.parse('1234567.891').format(fractionDigits: 2),
        '1 234 567,89',
      );
      expect(Decimal.parse('-1000').format(fractionDigits: 2), '-1 000,00');
      expect(Decimal.parse('999').format(), '999');
      expect(Decimal.parse('0.5').format(fractionDigits: 2), '0,50');
      expect(Decimal.parse('123456').format(groupSeparator: ''), '123456');
    });
  });

  group('properties (seeded random, 2000 cases each)', () {
    final rnd = Random(20260315);

    Decimal randomDecimal() {
      final digits = 1 + rnd.nextInt(24);
      final buf = StringBuffer(rnd.nextBool() ? '-' : '');
      for (var i = 0; i < digits; i++) {
        buf.write(rnd.nextInt(10));
      }
      final scale = rnd.nextInt(7);
      return DecimalUnits.fromMinorUnits(BigInt.parse(buf.toString()), scale);
    }

    test('toString/parse round-trip', () {
      for (var i = 0; i < 2000; i++) {
        final d = randomDecimal();
        final back = Decimal.parse(d.toString());
        expect(back, d);
        expect(back.scale, d.scale);
      }
    });

    test('display format/parse round-trip', () {
      for (var i = 0; i < 2000; i++) {
        final d = randomDecimal();
        expect(Decimal.parse(d.format()), d);
      }
    });

    test('(a + b) − b == a and a − a == 0', () {
      for (var i = 0; i < 2000; i++) {
        final a = randomDecimal();
        final b = randomDecimal();
        expect((a + b) - b, a);
        expect((a - a).isZero, isTrue);
      }
    });

    test('compareTo agrees with exact rational comparison', () {
      for (var i = 0; i < 2000; i++) {
        final a = randomDecimal();
        final b = randomDecimal();
        // Cross-multiply to the common denominator 10^(sa+sb).
        final left = a.units * BigInt.from(10).pow(b.scale);
        final right = b.units * BigInt.from(10).pow(a.scale);
        expect(a.compareTo(b).sign, left.compareTo(right).sign);
      }
    });

    test('rescale error is at most half a unit of the new scale', () {
      for (var i = 0; i < 2000; i++) {
        final a = randomDecimal();
        final target = rnd.nextInt(4);
        final r = a.rescale(target);
        final diff = (r - a).abs();
        final half = DecimalUnits.fromMinorUnits(BigInt.from(5), target + 1);
        expect(diff <= half, isTrue, reason: '$a → $r');
      }
    });
  });
}
