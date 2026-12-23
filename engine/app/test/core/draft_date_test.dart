import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/period_lock.dart';

/// «Робоча дата» of a new draft: every branch of [draftDateFor].
void main() {
  group('draftDateFor', () {
    final march = Period(2026, 3);
    const locked = DraftDate(
      null,
      outsidePeriod: true,
      reason: DraftDate.periodLocked,
    );

    test('today inside the working period', () {
      expect(
        draftDateFor(march, '2026-03-20', null),
        const DraftDate('2026-03-20'),
      );
      expect(draftDateFor(march, '2026-03-01', null).date, '2026-03-01');
      expect(draftDateFor(march, '2026-03-31', null).date, '2026-03-31');
      expect(draftDateFor(march, '2026-03-20', null).outsidePeriod, isFalse);
      expect(draftDateFor(march, '2026-03-20', null).reason, isNull);
    });

    test('a past working period gives its last day', () {
      // «Березень 2026», today 30.10.2026 → 31.03.2026.
      expect(draftDateFor(march, '2026-10-30', null).date, '2026-03-31');
      // February of a leap and of a common year.
      expect(
        draftDateFor(Period(2028, 2), '2028-06-01', null).date,
        '2028-02-29',
      );
      expect(
        draftDateFor(Period(2026, 2), '2026-06-01', null).date,
        '2026-02-28',
      );
    });

    test('a future working period gives its first day', () {
      expect(draftDateFor(march, '2026-01-15', null).date, '2026-03-01');
      expect(
        draftDateFor(Period(2027, 1), '2026-12-31', null).date,
        '2027-01-01',
      );
    });

    test('a locked day moves to the first open day of the period', () {
      expect(
        draftDateFor(march, '2026-03-10', '2026-03-15'),
        const DraftDate('2026-03-16'),
      );
      expect(
        draftDateFor(march, '2026-03-15', '2026-03-15').date,
        '2026-03-16',
      );
      // A past period locked up to the 20th: its last day is open.
      expect(
        draftDateFor(march, '2026-10-30', '2026-03-20').date,
        '2026-03-31',
      );
      // A future period whose first days are locked.
      expect(
        draftDateFor(march, '2026-01-15', '2026-03-05').date,
        '2026-03-06',
      );
      // The lock ends on the day before the last one.
      expect(
        draftDateFor(march, '2026-03-20', '2026-03-30').date,
        '2026-03-31',
      );
    });

    test('a period locked to its end: no date, outside the period', () {
      // The demo database: «Грудень 2025» locked to 31.12.2025, today
      // 30.10.2026.
      expect(
        draftDateFor(Period(2025, 12), '2026-10-30', '2025-12-31'),
        locked,
      );
      expect(draftDateFor(march, '2026-03-20', '2026-03-31'), locked);
      expect(draftDateFor(march, '2026-10-30', '2026-12-31'), locked);
      // The lock date is the 31st of a 31-day month: next day is April.
      expect(draftDateFor(march, '2026-03-31', '2026-03-31'), locked);
      // Leap February locked to its last day.
      expect(draftDateFor(Period(2028, 2), '2028-02-10', '2028-02-29'), locked);
    });

    test('a lock before the date does not matter', () {
      expect(
        draftDateFor(march, '2026-03-20', '2026-03-19').date,
        '2026-03-20',
      );
      expect(
        draftDateFor(march, '2026-10-30', '2026-02-28').date,
        '2026-03-31',
      );
      expect(draftDateFor(march, '2026-03-20', '').date, '2026-03-20');
    });

    test('an unparsable lock date is treated as the end of the period', () {
      // `period.lock.get` never returns such a value; the draft then goes to
      // the server, which checks the real lock.
      expect(draftDateFor(march, '2026-03-20', 'зламано'), locked);
    });
  });

  group('isDateInPeriod', () {
    final march = Period(2026, 3);
    test('bounds are inclusive', () {
      expect(isDateInPeriod('2026-03-01', march), isTrue);
      expect(isDateInPeriod('2026-03-31', march), isTrue);
      expect(isDateInPeriod('2026-02-28', march), isFalse);
      expect(isDateInPeriod('2026-04-01', march), isFalse);
    });
  });

  // One rule for every document entered «на підставі».
  group('basedOnDraftDate', () {
    test('the draft date when the base is not later', () {
      expect(basedOnDraftDate('2026-07-31', '2026-07-12', null), '2026-07-31');
    });

    test('not earlier than the base', () {
      // A customs declaration on a receipt of 05.08 in the working July.
      expect(basedOnDraftDate('2026-07-31', '2026-08-05', null), '2026-08-05');
    });

    test('a locked working period gives the date of the base', () {
      // July closed and locked to 31.07: not today (11.11), the receipt's date
      expect(basedOnDraftDate(null, '2026-08-05', '2026-07-31'), '2026-08-05');
    });

    test('a locked base gives the first open day', () {
      expect(basedOnDraftDate(null, '2026-07-20', '2026-07-31'), '2026-08-01');
    });
  });
}
