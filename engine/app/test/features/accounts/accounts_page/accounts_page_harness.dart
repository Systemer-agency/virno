// Harness of the chart of accounts (`AccountsPage`): the search and the
// table of the accounts.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/accounts/accounts_page/accounts_page.dart';

import '../../../harness_core/harness.dart';

class AccountsPageHarness extends Harness {
  AccountsPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AccountsPageHarness>(
    'план рахунків',
    _isPage,
    AccountsPageHarness.new,
  );

  static bool _isPage(Widget w) => w is AccountsPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  DsSearchFieldHarness get searchField =>
      byKey(DsSearchFieldHarness.kind, const Key('accounts-search'));

  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// A double click on the account named [name]: its card.
  Future<void> openAccount(String name) => table.rowWithText(name).open();
}
