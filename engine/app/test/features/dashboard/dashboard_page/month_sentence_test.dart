// Tests `MonthSentence`, the sentence at the head of the dashboard: it says
// «Усе вірно» and has the check mark only for a month that is really closed.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/closing/closing_models.dart';
import 'package:oblik/features/dashboard/dashboard_page/month_sentence.dart';

ClosingMonth _month(String status, {int errors = 0}) => ClosingMonth.fromJson({
  'period': '2026-11',
  'status': status,
  'summary': {'errors': errors},
});

void main() {
  void says(ClosingMonth month, int? unposted, String text, bool checked) {
    final sentence = MonthSentence.of(month, unposted: unposted);
    expect(sentence.text, text);
    expect(sentence.checked, checked, reason: text);
  }

  test('an open month tells what is left; it is never checked', () {
    says(_month('OPEN'), null, 'Листопад відкрито.', false);
    says(
      _month('OPEN'),
      0,
      'Листопад відкрито. Усі документи проведено.',
      false,
    );
    says(
      _month('OPEN'),
      1,
      'Листопад відкрито. Лишилося провести 1 документ.',
      false,
    );
    says(
      _month('OPEN'),
      5,
      'Листопад відкрито. Лишилося провести 5 документів.',
      false,
    );
  });

  test('a closed month is checked; all is right only with nothing left', () {
    says(_month('CLOSED'), 0, 'Листопад закрито. Усе вірно.', true);
    says(_month('CLOSED'), 2, 'Листопад закрито.', true);
    says(_month('CLOSED'), null, 'Листопад закрито.', true);
  });

  test('a month changed after closing or with errors is not checked', () {
    says(
      _month('NEEDS_RECLOSE'),
      0,
      'Листопад змінено після закриття. Закрийте його ще раз.',
      false,
    );
    says(
      _month('CLOSED', errors: 2),
      0,
      'Листопад ще не сходиться: 2 помилки.',
      false,
    );
    says(_month('BEFORE_START'), 0, 'Листопад передує початку обліку.', false);
  });
}
