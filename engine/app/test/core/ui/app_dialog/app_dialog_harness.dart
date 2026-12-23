import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';

import '../../../harness_core/harness.dart';

/// Drives `DialogHost`, the root of every dialog opened through
/// `showAppDialog`: the captured themes, [KeepsFocusHarness] and, for a
/// page-bound dialog, [ClosesWithPageHarness].
class DialogHostHarness extends Harness {
  DialogHostHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DialogHostHarness>(
    'діалог через showAppDialog',
    _isHost,
    DialogHostHarness.new,
  );

  static bool _isHost(Widget w) => w is DialogHost;

  /// Whether the dialog closes when the page under it changes.
  bool get isPageBound => widgetAs<DialogHost>().pageBound;

  /// The focus trap of the dialog.
  KeepsFocusHarness get keepsFocus => first(KeepsFocusHarness.kind);

  /// The guard that closes the dialog with its page (absent when the
  /// dialog is not page-bound).
  ClosesWithPageHarness get closesWithPage => first(ClosesWithPageHarness.kind);
}

/// Drives `KeepsFocus`: while the dialog is on top, the focus stays inside it.
class KeepsFocusHarness extends Harness {
  KeepsFocusHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<KeepsFocusHarness>(
    'утримання фокуса діалогом',
    _isTrap,
    KeepsFocusHarness.new,
  );

  static bool _isTrap(Widget w) => w is KeepsFocus;
}

/// `ClosesWithPage`: closes the dialog when the page under it changes.
class ClosesWithPageHarness extends Harness {
  ClosesWithPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ClosesWithPageHarness>(
    'закриття діалогу разом зі сторінкою',
    _isGuard,
    ClosesWithPageHarness.new,
  );

  static bool _isGuard(Widget w) => w is ClosesWithPage;
}

/// The dialogs opened through the seam on any harness.
extension DialogHostLookup on Harness {
  /// The top-most dialog opened through `showAppDialog`.
  DialogHostHarness get dialogHost => screen.last(DialogHostHarness.kind);

  /// How many dialogs opened through `showAppDialog` are open.
  int get dialogHostCount => screen.all(DialogHostHarness.kind).length;
}
