import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `ServerNotices`: the notices of a response of the server, a banner each.
class ServerNoticesHarness extends Harness {
  ServerNoticesHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ServerNoticesHarness>(
    'повідомлення відповіді сервера',
    _isNotices,
    ServerNoticesHarness.new,
  );

  static bool _isNotices(Widget w) => w is ServerNotices;

  /// The banners, one a notice, in the order of the response.
  List<NoticeBannerHarness> get banners => all(NoticeBannerHarness.kind);

  /// The messages of the notices, as shown.
  List<String> get messages => [for (final b in banners) b.message];

  /// The catalogue codes of the notices shown, in order.
  List<String> get codes => [
    for (final n in widgetAs<ServerNotices>().notices) n.code ?? '',
  ];
}

/// Drives the window of `showServerNoticesDialog`: the notices of a command
/// whose outcome the screen reports in one line.
class ServerNoticesDialogHarness extends AppDialogHarness {
  ServerNoticesDialogHarness(super.tester, super.root, super.description);

  static const dialogKey = Key('server-notices-dialog');

  static const kind = HarnessKind<ServerNoticesDialogHarness>(
    'вікно попереджень команди',
    _isDialog,
    ServerNoticesDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  ServerNoticesHarness get notices => first(ServerNoticesHarness.kind);
}

extension ServerNoticesDialogOnScreen on Harness {
  /// The window of a command's notices, found by its key.
  ServerNoticesDialogHarness get serverNoticesDialog => screen.byKey(
    ServerNoticesDialogHarness.kind,
    ServerNoticesDialogHarness.dialogKey,
  );
}
