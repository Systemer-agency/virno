// Harness for the banner of a new client build (`ClientUpdateBanner`): the
// notice and «Оновити програму» (the web client only).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/client_update_banner/client_update_banner.dart';

import '../../../harness_core/harness.dart';

class ClientUpdateBannerHarness extends Harness {
  ClientUpdateBannerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ClientUpdateBannerHarness>(
    'оновлення клієнта',
    _isBanner,
    ClientUpdateBannerHarness.new,
  );

  static bool _isBanner(Widget w) => w is ClientUpdateBanner;

  /// The strip's coming and going ([DsAppear]).
  DsAppearHarness get appear => first(DsAppearHarness.kind);

  /// The notice; absent while the server runs the build of the client.
  NoticeBannerHarness get notice =>
      byKey(NoticeBannerHarness.kind, const Key('client-update-banner'));

  /// «Оновити програму»: loads the web client again; the desktop build has
  /// none.
  ButtonHarness get reloadButton => button(const Key('client-update-reload'));

  Future<void> reload() => reloadButton.tap();
}

/// The shell banner on any harness.
extension ClientUpdateBannerLookup on Harness {
  ClientUpdateBannerHarness get clientUpdate =>
      screen.first(ClientUpdateBannerHarness.kind);
}
