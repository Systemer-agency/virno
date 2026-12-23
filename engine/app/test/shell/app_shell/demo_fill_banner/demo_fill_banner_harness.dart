// Harness for the strip of the demo data being filled in the background
// (`DemoFillBanner`): the notice, «Зупинити» and «Закрити».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/demo_fill_banner/demo_fill_banner.dart';

import '../../../harness_core/harness.dart';

class DemoFillBannerHarness extends Harness {
  DemoFillBannerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DemoFillBannerHarness>(
    'заповнення демо-даних',
    _isBanner,
    DemoFillBannerHarness.new,
  );

  static bool _isBanner(Widget w) => w is DemoFillBanner;

  /// The strip's coming and going ([DsAppear]).
  DsAppearHarness get appear => first(DsAppearHarness.kind);

  /// The notice; absent while no filling is running and no outcome is shown.
  NoticeBannerHarness get notice =>
      byKey(NoticeBannerHarness.kind, const Key('demo-fill-banner'));

  /// «Зупинити» while the filling runs.
  ButtonHarness get stopButton => button(const Key('demo-fill-stop'));

  /// «Закрити» of the outcome.
  ButtonHarness get closeButton => button(const Key('demo-fill-close'));
}

/// The shell strip on any harness.
extension DemoFillBannerLookup on Harness {
  DemoFillBannerHarness get demoFill =>
      screen.first(DemoFillBannerHarness.kind);
}
