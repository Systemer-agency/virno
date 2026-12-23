// «Реєстр для банку…» of «Виплата зарплати»: only for a payment
// through the bank, available when printing is, with the reason of the
// server otherwise.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/payroll/payroll_api.dart';
import 'package:oblik/features/payroll/payroll_contributions.dart';

Document _payment(String method, {Object? actions}) => Document.fromJson({
  'id': 'd1',
  'type': salaryPaymentDoc,
  'org': 'o1',
  'date': '2026-04-05',
  'header': {'method': method},
  'availableActions': ?actions,
});

Future<String?> _run() async => null;

void main() {
  test('a payment through the bank has «Реєстр для банку…»', () {
    final actions = bankRegisterActionsOf(_payment('BANK'), _run);
    expect([for (final a in actions) a.id], ['bankRegister']);
    expect(actions.single.label, 'Реєстр для банку…');
    expect(actions.single.enabled, isTrue);
  });

  test('a payment out of a cash desk has none', () {
    expect(bankRegisterActionsOf(_payment('CASH'), _run), isEmpty);
  });

  test('without the right to print it is disabled with the reason', () {
    final actions = bankRegisterActionsOf(
      _payment(
        'BANK',
        actions: [
          {
            'id': 'print',
            'enabled': false,
            'reason': 'Немає права «Друк» для документів «Виплати зарплати»',
          },
        ],
      ),
      _run,
    );
    expect(actions.single.enabled, isFalse);
    expect(
      actions.single.disabledReason,
      'Немає права «Друк» для документів «Виплати зарплати»',
    );
  });
}
