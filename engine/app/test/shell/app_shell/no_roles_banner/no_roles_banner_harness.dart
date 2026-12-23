// Harness for the strip shown to a user without roles (`NoRolesBanner`): the
// notice, absent for anyone with a role.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/no_roles_banner/no_roles_banner.dart';

import '../../../harness_core/harness.dart';

class NoRolesBannerHarness extends Harness {
  NoRolesBannerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NoRolesBannerHarness>(
    'немає ролей',
    _isBanner,
    NoRolesBannerHarness.new,
  );

  static bool _isBanner(Widget w) => w is NoRolesBanner;

  /// The strip's coming and going ([DsAppear]).
  DsAppearHarness get appear => first(DsAppearHarness.kind);

  /// The notice; absent while the user has a role.
  NoticeBannerHarness get notice =>
      byKey(NoticeBannerHarness.kind, const Key('no-roles-banner'));
}

/// The shell strip on any harness.
extension NoRolesBannerLookup on Harness {
  NoRolesBannerHarness get noRoles => screen.first(NoRolesBannerHarness.kind);
}
