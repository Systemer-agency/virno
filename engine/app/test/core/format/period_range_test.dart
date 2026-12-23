import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/format/period_range.dart';

PeriodRange _r(String from, String to) =>
    PeriodRange(DateTime.parse(from), DateTime.parse(to));

void main() {
  group('PeriodPreset', () {
    final working = Period(2026, 2);

    // The ready periods of a period field, on 20.03.2026
    test('every preset on a day in the middle of a quarter', () {
      final today = DateTime(2026, 3, 20);
      final got = {
        for (final p in PeriodPreset.values) p: p.rangeOn(today, working),
      };
      expect(got, {
        PeriodPreset.thisMonth: _r('2026-03-01', '2026-03-31'),
        PeriodPreset.lastMonth: _r('2026-02-01', '2026-02-28'),
        PeriodPreset.thisQuarter: _r('2026-01-01', '2026-03-31'),
        PeriodPreset.lastQuarter: _r('2025-10-01', '2025-12-31'),
        PeriodPreset.yearToDate: _r('2026-01-01', '2026-03-20'),
        PeriodPreset.thisYear: _r('2026-01-01', '2026-12-31'),
        PeriodPreset.lastYear: _r('2025-01-01', '2025-12-31'),
        PeriodPreset.workingPeriod: _r('2026-02-01', '2026-02-28'),
      });
    });

    test('the last month and quarter on the border of a year', () {
      final today = DateTime(2027, 1, 5);
      expect(
        PeriodPreset.lastMonth.rangeOn(today, working),
        _r('2026-12-01', '2026-12-31'),
      );
      expect(
        PeriodPreset.lastQuarter.rangeOn(today, working),
        _r('2026-10-01', '2026-12-31'),
      );
      expect(
        PeriodPreset.thisQuarter.rangeOn(today, working),
        _r('2027-01-01', '2027-03-31'),
      );
      expect(
        PeriodPreset.lastYear.rangeOn(today, working),
        _r('2026-01-01', '2026-12-31'),
      );
      // «З початку року» in January: the days of this January so far
      expect(
        PeriodPreset.yearToDate.rangeOn(today, working),
        _r('2027-01-01', '2027-01-05'),
      );
      expect(
        PeriodPreset.yearToDate.rangeOn(DateTime(2027, 1, 1), working),
        _r('2027-01-01', '2027-01-01'),
      );
    });

    test('February of a leap year has 29 days', () {
      expect(
        PeriodPreset.lastMonth.rangeOn(DateTime(2028, 3, 10), working),
        _r('2028-02-01', '2028-02-29'),
      );
      expect(
        PeriodPreset.workingPeriod.rangeOn(
          DateTime(2028, 3, 10),
          Period(2028, 2),
        ),
        _r('2028-02-01', '2028-02-29'),
      );
    });

    test('every quarter ends on its last day', () {
      for (final (q, from, to) in [
        (1, '2026-01-01', '2026-03-31'),
        (2, '2026-04-01', '2026-06-30'),
        (3, '2026-07-01', '2026-09-30'),
        (4, '2026-10-01', '2026-12-31'),
      ]) {
        final day = DateTime.parse(from).add(const Duration(days: 40));
        expect(PeriodPreset.thisQuarter.rangeOn(day, working), _r(from, to));
        expect(PeriodRange.quarter(2026, q), _r(from, to));
      }
    });

    test('the preset of a period is found by its days', () {
      final today = DateTime(2026, 3, 20);
      expect(
        PeriodPreset.of(_r('2026-02-01', '2026-02-28'), today, Period(2026, 3)),
        PeriodPreset.lastMonth,
      );
      expect(
        PeriodPreset.of(_r('2026-02-03', '2026-02-28'), today, working),
        isNull,
      );
    });
  });

  group('parsePeriodShorthand', () {
    final ref = DateTime(2026, 3, 20);
    PeriodRange? p(String s) => parsePeriodShorthand(s, reference: ref);

    test('a month', () {
      for (final s in ['03.2026', '3.2026', '03/2026', '032026', '2026-03']) {
        expect(p(s), _r('2026-03-01', '2026-03-31'), reason: s);
      }
      expect(p('02.2028'), _r('2028-02-01', '2028-02-29'));
      expect(p('13.2026'), isNull);
    });

    test('a quarter', () {
      for (final s in ['1кв2026', '1 кв 2026', '1КВ2026', '1к26', '1q2026']) {
        expect(p(s), _r('2026-01-01', '2026-03-31'), reason: s);
      }
      expect(p('4кв2025'), _r('2025-10-01', '2025-12-31'));
      expect(p('5кв2026'), isNull);
    });

    test('a year', () {
      expect(p('2026'), _r('2026-01-01', '2026-12-31'));
      expect(p('2025'), _r('2025-01-01', '2025-12-31'));
    });

    // Four digits that form a date (`2010` is 20.10) stay a date; «р» marks a
    // year.
    test('a year with «р» — also one whose digits are a date', () {
      expect(p('2010'), isNull);
      for (final s in ['2010р', '2010 р.', '2010Р', 'р2010', 'р. 2010']) {
        expect(p(s), _r('2010-01-01', '2010-12-31'), reason: s);
      }
      expect(p('2026р'), _r('2026-01-01', '2026-12-31'));
      expect(p('1899р'), isNull);
      expect(p('20р'), isNull);
    });

    // A date stays a date: the period field reads a short form only where no
    // date is meant.
    test('a date is no short period', () {
      for (final s in ['15.03.2026', '150326', '15', '1503', '2012']) {
        expect(p(s), isNull, reason: s);
      }
      expect(p(''), isNull);
      expect(p('абв'), isNull);
    });

    test('the beginning of a short period is no error yet', () {
      for (final s in [
        '1',
        '1к',
        '1кв',
        '1 кв 20',
        '1кв20',
        '03.',
        '03.20',
        '0320',
        '2026-',
        '202',
        '2010р',
        '2010 р',
        'р',
        'р20',
      ]) {
        expect(isPeriodShorthandPrefix(s), isTrue, reason: s);
      }
      for (final s in ['5кв', '1x', 'кв', '32', '13.2', '3201', '15р', 'р3']) {
        expect(isPeriodShorthandPrefix(s), isFalse, reason: s);
      }
    });
  });
}
