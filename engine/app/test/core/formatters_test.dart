import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/currency.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/models/meta.dart';

void main() {
  // The code of the national currency the server names (`meta.model`
  // `nationalCurrency`), installed as reading the model installs it.
  setUpAll(() => installNationalCurrency('UAH'));

  const nb = ' ';

  group('Fmt numbers', () {
    test('amount always has two decimals and uk grouping', () {
      expect(Fmt.amount('1234.5'), '1${nb}234,50');
      expect(Fmt.amount('1200'), '1${nb}200,00');
      expect(Fmt.amount('-0.005'), '-0,01');
      expect(Fmt.amount(null), '');
      expect(Fmt.amount(''), '');
    });

    test('amountIn: a foreign currency follows the amount', () {
      expect(Fmt.amountIn('30000', 'USD'), '30${nb}000,00 USD');
      expect(Fmt.amountIn('72000', null), '72${nb}000,00');
      expect(Fmt.amountIn('72000', 'UAH'), '72${nb}000,00');
      expect(Fmt.amountIn(null, 'USD'), '');
    });

    test('money: an amount on its own names hryvnias too', () {
      expect(Fmt.money('72000'), '72${nb}000,00$nbгрн');
      expect(Fmt.money('72000', 'UAH'), '72${nb}000,00$nbгрн');
      expect(Fmt.money('30000', 'USD'), '30${nb}000,00 USD');
      expect(Fmt.money(null), '');
    });

    test('qty, price, rate scales', () {
      expect(Fmt.qty('2'), '2,000');
      expect(Fmt.price('600'), '600,0000');
      expect(Fmt.rate('41.25'), '41,2500');
      expect(Fmt.rate('41.0000'), '41,0000');
      expect(Fmt.decimal('12.50'), '12,50');
    });

    test('a rate of the NBU keeps all its decimals', () {
      expect(Fmt.rate('0.0017576'), '0,0017576');
      expect(Fmt.rate('0.28855'), '0,28855');
      expect(
        Fmt.normalizeNumberInput('0,0017576', FieldKind.rate),
        '0.0017576',
      );
      expect(Fmt.normalizeNumberInput('41,25', FieldKind.rate), '41.2500');
      expect(
        Fmt.normalizeNumberInput('0,123456785', FieldKind.rate),
        '0.12345679',
      );
    });

    test('percent writes a fraction of the server as percent', () {
      expect(Fmt.percent('0.03'), '3 %');
      expect(Fmt.percent('0.185'), '18,5 %');
      expect(Fmt.percent('0.2000'), '20 %');
      expect(Fmt.percent('12'), '1${nb}200 %');
      expect(Fmt.percent('0.955', scale: 0), '96 %');
      expect(Fmt.percent('0.954', scale: 0), '95 %');
      expect(Fmt.percent(Decimal.parse('1'), scale: 0), '100 %');
      expect(Fmt.percent(null), '');
      expect(Fmt.percent('н/д'), '');
      expect(Fmt.wholePercent('0.955'), 96);
      expect(Fmt.wholePercent(Decimal.parse('0.6')), 60);
      expect(Fmt.wholePercent(null), 0);
    });

    test('non-numeric text passes through', () {
      expect(Fmt.amount('н/д'), 'н/д');
    });

    test('byKind', () {
      expect(Fmt.byKind(FieldKind.amount, '10'), '10,00');
      expect(Fmt.byKind(FieldKind.date, '2026-03-05'), '05.03.2026');
      expect(Fmt.byKind(FieldKind.bool_, true), 'Так');
      expect(Fmt.byKind(FieldKind.bool_, false), 'Ні');
      expect(Fmt.byKind(FieldKind.int_, 3), '3');
      expect(Fmt.byKind(FieldKind.string, 'abc'), 'abc');
    });

    test('plain numbers (years, codes) have no thousands separators', () {
      expect(Fmt.byKind(FieldKind.int_, 2012), '2${nb}012');
      expect(Fmt.byKind(FieldKind.int_, 2012, plain: true), '2012');
      expect(Fmt.byKind(FieldKind.int_, '12345', plain: true), '12345');
      expect(Fmt.byKind(FieldKind.decimal, '1234.5', plain: true), '1234,5');
      expect(Fmt.byKind(FieldKind.string, '2012', plain: true), '2012');
      expect(Fmt.byKind(FieldKind.int_, null, plain: true), '');
    });

    test('normalizeNumberInput takes a common fraction exactly and explains '
        'one without a finite decimal', () {
      expect(Fmt.normalizeNumberInput('1/4', FieldKind.decimal), '0.25');
      expect(Fmt.normalizeNumberInput('1 / 2', FieldKind.decimal), '0.5');
      expect(Fmt.normalizeNumberInput('3/8', FieldKind.decimal), '0.375');
      expect(Fmt.normalizeNumberInput('1/4', FieldKind.amount), '0.25');
      expect(Fmt.normalizeNumberInput('0,5/2', FieldKind.decimal), '0.25');
      expect(Fmt.normalizeNumberInput('-1/5', FieldKind.decimal), '-0.2');
      expect(Fmt.normalizeNumberInput('12/4', FieldKind.int_), '3');
      for (final kind in [FieldKind.decimal, FieldKind.amount]) {
        expect(
          () => Fmt.normalizeNumberInput('1/3', kind),
          throwsA(
            isA<FormatException>().having(
              (e) => e.message,
              'message',
              contains('«1/3» не має точного десяткового запису'),
            ),
          ),
        );
      }
      // Exact, but longer than the field keeps: explained, not rounded.
      expect(Fmt.normalizeNumberInput('3/8', FieldKind.qty), '0.375');
      expect(
        () => Fmt.normalizeNumberInput('3/8', FieldKind.amount),
        throwsA(
          isA<FormatException>().having(
            (e) => e.message,
            'message',
            allOf(contains('0,375'), contains('2 знаки')),
          ),
        ),
      );
      expect(
        () => Fmt.normalizeNumberInput('1/0', FieldKind.decimal),
        throwsFormatException,
      );
      expect(
        () => Fmt.normalizeNumberInput('1/', FieldKind.decimal),
        throwsFormatException,
      );
    });

    test('normalizeNumberInput converts to wire form', () {
      expect(Fmt.normalizeNumberInput('1 234,5', FieldKind.amount), '1234.50');
      expect(Fmt.normalizeNumberInput('2', FieldKind.qty), '2.000');
      expect(Fmt.normalizeNumberInput('0,12345', FieldKind.price), '0.1235');
      expect(Fmt.normalizeNumberInput('12,500', FieldKind.decimal), '12.5');
      expect(Fmt.normalizeNumberInput('7', FieldKind.int_), '7');
      expect(Fmt.normalizeNumberInput('  ', FieldKind.amount), isNull);
      expect(
        () => Fmt.normalizeNumberInput('7,5', FieldKind.int_),
        throwsFormatException,
      );
      expect(
        () => Fmt.normalizeNumberInput('abc', FieldKind.amount),
        throwsFormatException,
      );
    });

    test('numberForEditing has no grouping', () {
      expect(Fmt.numberForEditing('1234567.80'), '1234567,80');
      expect(Fmt.numberForEditing(null), '');
    });
  });

  group('Fmt dates', () {
    final ref = DateTime(2026, 3, 20);

    test('display', () {
      expect(Fmt.date('2026-03-15'), '15.03.2026');
      expect(Fmt.date(''), '');
      expect(Fmt.date('not a date'), 'not a date');
    });

    // `+` / `-` move the date by a day and `т` inserts the business date; `-`
    // stays a separator until the date is complete.
    test('dateKeyInput: + and - move the date, т puts today', () {
      String? key(String text, String ch) =>
          Fmt.dateKeyInput(text, ch, today: ref);
      expect(key('15.03.2026', '+'), '16.03.2026');
      expect(key('31.12.2025', '+'), '01.01.2026');
      expect(key('01.03.2024', '-'), '29.02.2024');
      expect(key('2026-03-15', '-'), '14.03.2026');
      expect(key('15032026', '-'), '14.03.2026');
      expect(key('', '+'), '20.03.2026');
      expect(key('3112', '+'), '01.01.2027');
      expect(key('15.03.2026', 'т'), '20.03.2026');
      expect(key('', 't'), '20.03.2026');
      expect(key('15.03.2026', 'Т'), '20.03.2026');
      // `-` while the date is not whole yet is typed as a separator
      expect(key('31', '-'), isNull);
      expect(key('31-12', '-'), isNull);
      expect(key('2025', '-'), isNull);
      expect(key('', '-'), isNull);
      // `+` leaves text that is not a date unchanged.
      expect(key('32', '+'), '32');
      // other characters are typed
      expect(key('15.03.2026', '5'), isNull);
      expect(key('15.03.2026', '.'), isNull);
    });

    test('parseDateInput accepts common typing styles', () {
      expect(Fmt.parseDateInput('15.03.2026', reference: ref), '2026-03-15');
      expect(Fmt.parseDateInput('5.3.26', reference: ref), '2026-03-05');
      expect(Fmt.parseDateInput('15/03/2026', reference: ref), '2026-03-15');
      expect(Fmt.parseDateInput('15032026', reference: ref), '2026-03-15');
      expect(Fmt.parseDateInput('150326', reference: ref), '2026-03-15');
      expect(Fmt.parseDateInput('2026-03-15', reference: ref), '2026-03-15');
      expect(Fmt.parseDateInput('7', reference: ref), '2026-03-07');
      expect(Fmt.parseDateInput('0704', reference: ref), '2026-04-07');
      expect(Fmt.parseDateInput('1.4', reference: ref), '2026-04-01');
    });

    // A two-digit year is the nearest one at most 20 years ahead of the
    // working date: dates of birth typed short go to the 1900s.
    test('a two-digit year is at most 20 years ahead, else last century', () {
      expect(Fmt.parseDateInput('12.05.85', reference: ref), '1985-05-12');
      expect(Fmt.parseDateInput('120585', reference: ref), '1985-05-12');
      expect(Fmt.parseDateInput('01.01.00', reference: ref), '2000-01-01');
      expect(Fmt.parseDateInput('31.12.46', reference: ref), '2046-12-31');
      expect(Fmt.parseDateInput('01.01.47', reference: ref), '1947-01-01');
      expect(Fmt.parseDateInput('01.01.99', reference: ref), '1999-01-01');
      expect(Fmt.parsePeriodInput('12.85', reference: ref), '1985-12');
      expect(Fmt.parsePeriodInput('12.25', reference: ref), '2025-12');
      expect(Fmt.parsePeriodInput('1285', reference: ref), '1985-12');
      expect(Fmt.expandTwoDigitYear(85, 2026), 1985);
      expect(Fmt.expandTwoDigitYear(46, 2026), 2046);
      expect(Fmt.expandTwoDigitYear(47, 2026), 1947);
      expect(Fmt.expandTwoDigitYear(10, 2095), 2110);
    });

    test('parseDateInput rejects impossible dates', () {
      expect(Fmt.parseDateInput('31.02.2026', reference: ref), isNull);
      expect(Fmt.parseDateInput('29.02.2025', reference: ref), isNull);
      expect(Fmt.parseDateInput('29.02.2024', reference: ref), '2024-02-29');
      expect(Fmt.parseDateInput('13/13/2026', reference: ref), isNull);
      expect(Fmt.parseDateInput('abc', reference: ref), isNull);
      expect(Fmt.parseDateInput('', reference: ref), isNull);
    });

    // No typed digit is lost. While typing, a prefix of `22.12.2025` /
    // `22122025` must not count as a date: `22.12.20` and `221220` already
    // parse as 22.12.2020, `22.1` as 22 January.
    test('isCompleteDateInput: only text further typing cannot change', () {
      for (final complete in [
        '22.12.2025',
        '5.3.2026',
        '22/12/2025',
        '22-12-2025',
        ' 22.12.2025 ',
        '22122025',
        '2025-12-22',
      ]) {
        expect(Fmt.isCompleteDateInput(complete), isTrue, reason: complete);
      }
      for (final prefix in [
        '',
        '2',
        '22',
        '22.',
        '22.1',
        '22.12',
        '22.12.',
        '22.12.2',
        '22.12.20',
        '22.12.202',
        '2212',
        '221220',
        '2212202',
        '2025',
        '2025-12',
        '2025-12-2',
      ]) {
        expect(Fmt.isCompleteDateInput(prefix), isFalse, reason: prefix);
      }
    });

    // A prefix of a date is not an error (otherwise the «Формат дати» error
    // flickers while a valid date is still being typed, such as `15112` on the
    // way to `151125`); text that no further typing can complete is.
    test('isDateInputPrefix: text further typing can turn into a date', () {
      for (final prefix in [
        '',
        '1',
        '15',
        '151',
        '1511',
        '15112',
        '151125',
        '1511202',
        '15112025',
        '0',
        '05',
        '051',
        '0',
        '29.02',
        '2902',
        '29.02.202',
        '29.02.2024',
        '5.',
        '5.3',
        '5.3.',
        '5.3.2',
        '15.1',
        '15.11.',
        '15.11.20',
        '31.12.2025',
        '2',
        '20',
        '202',
        '2025',
        '2025-',
        '2025-1',
        '2025-12-',
        '2025-12-2',
        '2025-12-22',
      ]) {
        expect(Fmt.isDateInputPrefix(prefix), isTrue, reason: prefix);
      }
      for (final dead in [
        '32',
        '45',
        '3201',
        '1513',
        '052',
        '3102',
        '0.',
        '00',
        '15.13',
        '15.0.',
        '31.04.',
        '30.02',
        '29.02.2025',
        '15.11.20255',
        '151120255',
        '15..',
        '1.2.3.4',
        '2025-13',
        '2025-02-30',
        '3000-',
        'abc',
      ]) {
        expect(Fmt.isDateInputPrefix(dead), isFalse, reason: dead);
      }
    });

    test('dateTime shows local time', () {
      final local = DateTime(2026, 3, 15, 9, 5);
      expect(Fmt.dateTime(local.toIso8601String()), '15.03.2026 09:05');
    });
  });

  group('Period', () {
    test('parse, label, bounds', () {
      final p = Period.parse('2026-02');
      expect(p.label, 'Лютий 2026');
      expect(p.fromIso, '2026-02-01');
      expect(p.toIso, '2026-02-28');
      expect(Period(2024, 2).toIso, '2024-02-29');
      expect(p.toString(), '2026-02');
    });

    test('navigation across years', () {
      expect(Period(2026, 12).next(), Period(2027, 1));
      expect(Period(2026, 1).previous(), Period(2025, 12));
      expect(Period(2026, 1).compareTo(Period(2025, 12)), greaterThan(0));
    });

    test('invalid', () {
      expect(Period.tryParse('2026-13'), isNull);
      expect(Period.tryParse('2026-3'), isNull);
      expect(Period.tryParse(null), isNull);
      expect(() => Period(2026, 0), throwsRangeError);
    });

    // No typed digit is lost. While typing, a prefix of `12.2025` must not
    // count as a month: `12.20` already parses as December 2020, a bare `1` as
    // January of the current year.
    test('isCompletePeriodInput: only text further typing cannot change', () {
      for (final complete in [
        '12.2025',
        '3.2026',
        '03/2026',
        '3-2026',
        '3 2026',
        ' 12.2025 ',
        '2025-12',
      ]) {
        expect(Fmt.isCompletePeriodInput(complete), isTrue, reason: complete);
      }
      for (final prefix in [
        '',
        '1',
        '12',
        '12.',
        '12.2',
        '12.20',
        '12.202',
        '2025',
        '2025-',
        '2025-1',
      ]) {
        expect(Fmt.isCompletePeriodInput(prefix), isFalse, reason: prefix);
      }
    });

    // The same for a month: `12.20` on the way to `12.2025` is
    // not an error, `13` is.
    test('a month typed as digits only: ММРРРР and ММРР', () {
      expect(
        Fmt.parsePeriodInput('102026', reference: DateTime(2026, 3, 10)),
        '2026-10',
      );
      expect(
        Fmt.parsePeriodInput('1026', reference: DateTime(2026, 3, 10)),
        '2026-10',
      );
      expect(
        Fmt.parsePeriodInput('032025', reference: DateTime(2026, 3, 10)),
        '2025-03',
      );
      expect(
        Fmt.parsePeriodInput('132026', reference: DateTime(2026, 3, 10)),
        isNull,
      );
      expect(
        Fmt.parsePeriodInput('2025', reference: DateTime(2026, 3, 10)),
        isNull,
      );
      expect(Fmt.isCompletePeriodInput('102026'), isTrue);
      expect(Fmt.isCompletePeriodInput('1026'), isFalse);
    });

    test('the first day of a month is that month, another day is not', () {
      final ref = DateTime(2026, 3, 10);
      for (final typed in [
        '01.12.2026',
        '1.12.2026',
        '01/12/26',
        '2026-12-01',
        '01122026',
      ]) {
        expect(
          Fmt.parsePeriodInput(typed, reference: ref),
          '2026-12',
          reason: typed,
        );
        expect(Fmt.periodInputIsDay(typed, reference: ref), isNull);
      }
      for (final typed in ['15.12.2026', '15.12.26', '2026-12-15']) {
        expect(Fmt.parsePeriodInput(typed, reference: ref), isNull);
        expect(
          Fmt.periodInputIsDay(typed, reference: ref),
          'Потрібен місяць, а не день: 12.2026',
          reason: typed,
        );
      }
      expect(Fmt.periodInputIsDay('13.2026', reference: ref), isNull);
      expect(Fmt.isCompletePeriodInput('01.12.2026'), isTrue);
      expect(Fmt.isCompletePeriodInput('01.12.20'), isFalse);
      const whole = '01.12.2026';
      for (var i = 1; i <= whole.length; i++) {
        final prefix = whole.substring(0, i);
        expect(Fmt.isPeriodInputPrefix(prefix), isTrue, reason: prefix);
      }
    });

    test('isPeriodInputPrefix: text further typing can turn into a month', () {
      for (final prefix in [
        '',
        '0',
        '1',
        '03',
        '12',
        '12.',
        '12.2',
        '12.20',
        '12.202',
        '12.2025',
        '3 2026',
        // Digits only, as a date without dots.
        '122',
        '1020',
        '10202',
        '102026',
        '2025',
        '2025-',
        '2025-1',
        '2025-12',
      ]) {
        expect(Fmt.isPeriodInputPrefix(prefix), isTrue, reason: prefix);
      }
      for (final dead in [
        '13',
        '00',
        '132',
        '0020',
        '1020266',
        '13.',
        '0.',
        '12.20255',
        '2025-13',
        '2025-2',
        '3000',
        'x',
      ]) {
        expect(Fmt.isPeriodInputPrefix(dead), isFalse, reason: dead);
      }
    });
  });
}
