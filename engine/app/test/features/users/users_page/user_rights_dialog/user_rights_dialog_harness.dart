// Harness of «Права користувача «…»» (`UserRightsDialog`): his roles, «усі
// права», the search and the table «Право» / «Чому».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/users/users_page/user_rights_dialog/user_rights_dialog.dart';

import '../../../../harness_core/harness.dart';

class UserRightsDialogHarness extends AppDialogHarness {
  UserRightsDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<UserRightsDialogHarness>(
    'права користувача',
    _isDialog,
    UserRightsDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is UserRightsDialog;

  /// «Ролі: Касир · прав: 2».
  String get roles =>
      byKey(WidgetHarness.kind, const Key('user-rights-roles')).text;

  /// «Роль дає всі права програми…».
  NoticeBannerHarness get allBanner =>
      byKey(NoticeBannerHarness.kind, const Key('user-rights-all'));

  DsSearchFieldHarness get search =>
      byKey(DsSearchFieldHarness.kind, const Key('user-rights-search'));

  DenseTableHarness get table => first(ListBuilderHarness.kind).table;
}
