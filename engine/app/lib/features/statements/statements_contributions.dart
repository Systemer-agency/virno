import '../../core/modules/slot.dart';
import '../closing/closing_slots.dart';

/// What the client module `statements` of `statements/` adds to the slots of the
/// generic screens (`statements_module.dart`).
final statementsContributions = <Contribution>[
  // The financial statements of a month in the menu «Звіти» of «Закриття
  // періоду», after «Оборотно-сальдова відомість».
  closingPage.add(
    const ClosingExtension(
      reports: [
        ClosingReport(
          'statements.balance_sheet',
          'Баланс (форма 1-м)',
          order: 30,
        ),
        ClosingReport(
          'statements.income_statement',
          'Звіт про фінансові результати (форма 2-м)',
          order: 40,
        ),
      ],
    ),
  ),
];
