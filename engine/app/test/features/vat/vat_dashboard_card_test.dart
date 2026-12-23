// Tests the data behind the dashboard panel «Реєстрація податкових накладних»
// (`vat/vat_dashboard_card.dart`): the days left to a deadline, the window of
// the working period and the ЄРПН status labels. The panel itself is tested
// with the dashboard (dashboard_page_test.dart).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/features/vat/vat_dashboard_card.dart';

void main() {
  group('the deadlines of the dashboard', () {
    test('days left are calendar days, negative when overdue', () {
      const d = VatDashDeadline(
        docId: 'x',
        number: 'ПН-1',
        deadline: '2026-03-31',
        status: 'DRAFT',
      );
      expect(d.daysLeft(DateTime(2026, 3, 20, 23, 59)), 11);
      expect(d.daysLeft(DateTime(2026, 3, 31)), 0);
      expect(d.daysLeft(DateTime(2026, 4, 2)), -2);
      // Across the DST switch on 29.03.2026.
      expect(d.daysLeft(DateTime(2026, 3, 28)), 3);
      expect(
        const VatDashDeadline(
          docId: 'x',
          number: '',
          deadline: 'невідомо',
          status: '',
        ).daysLeft(DateTime(2026)),
        isNull,
      );
      expect(deadlineText(0), 'сьогодні');
      expect(deadlineText(3), 'залишилось 3 дн.');
      expect(deadlineText(-5), 'прострочено на 5 дн.');
      expect(deadlineText(null), '');
    });

    test('the deadline window starts with the previous month', () {
      final w = vatDeadlineWindow(Period(2026, 1));
      expect(w.from, '2025-12-01');
      expect(w.to, '2026-01-31');
    });

    test('statuses have Ukrainian labels; registered ones are closed', () {
      expect(vatStatusLabel('REGISTERED'), 'Зареєстровано');
      expect(vatStatusLabel('SUSPENDED'), 'Зупинено');
      expect(vatStatusLabel('REJECTED'), 'Відмовлено');
      expect(vatStatusLabel('NOT_SUBMITTED'), 'Не подано');
      expect(vatStatusLabel('AWAITING_BUYER'), 'Очікує реєстрації покупцем');
      expect(vatStatusLabel('something_new'), 'something_new');
      expect(
        const VatDashDeadline(
          docId: 'x',
          number: '',
          deadline: '2026-03-01',
          status: 'REGISTERED',
        ).isOpen,
        isFalse,
      );
    });
  });
}
