// Drives «Фінансові умови» around the fields of a contract card
// (`FinanceTerms`, an addition of `finance` to the card): the fields and, once
// the financial kind is chosen, the panels beside them.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/finance/finance_terms/finance_terms.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import '../finance_panel_harness.dart';

class FinanceTermsHarness extends Harness {
  FinanceTermsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FinanceTermsHarness>(
    'фінансові умови довкола полів договору',
    _isTerms,
    FinanceTermsHarness.new,
  );

  static bool _isTerms(Widget w) => w is FinanceTerms;

  /// The panels of the terms (only for a contract of a financial kind).
  FinanceContractPanelsHarness get panels =>
      first(FinanceContractPanelsHarness.kind);
}

extension FinanceTermsOfApp on TestApp {
  /// The terms around the fields of the open contract card.
  FinanceTermsHarness get financeTerms => harness(FinanceTermsHarness.kind);
}
