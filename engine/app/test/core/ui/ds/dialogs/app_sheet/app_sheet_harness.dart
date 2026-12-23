import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `AppSheet`, the bottom sheet of a phone: where it is, its handle,
/// pulling it down with a finger. On a tablet and a desktop it is the window of
/// `AppDialog`.
class AppSheetHarness extends Harness {
  AppSheetHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AppSheetHarness>(
    'нижній аркуш',
    _isSheet,
    AppSheetHarness.new,
  );

  static bool _isSheet(Widget w) => w is AppSheet;

  String get title => widgetAs<AppSheet>().title;

  /// On a tablet and a desktop: the dialog window it is.
  AppDialogHarness get window => first(AppDialogHarness.kind);

  /// Whether it is a window of `AppDialog` (not a phone).
  bool get isWindow => has(AppDialogHarness.kind);

  /// Its motion with the route.
  DialogTransitionHarness get motion => first(DialogTransitionHarness.kind);

  /// The drag handle (its button «Закрити»).
  WidgetHarness get handle => byKey(WidgetHarness.kind, AppSheet.handleKey);

  /// The sheet as painted: its `Material`, moved by the pull and the
  /// motion.
  Rect get sheetRect {
    for (final d in descendantsOf(element)) {
      if (d.widget is Material) {
        return tester.getRect(elementFinder(d, 'аркуш'));
      }
    }
    throw HarnessFailure('$description: немає аркуша.');
  }

  /// Pulls the sheet [dy] down by its handle with a finger and releases it
  /// slowly; with [settle] `false`, does not wait for it to settle.
  Future<void> pullDown(double dy, {bool settle = true}) async {
    await HarnessFinger.press(
      () => tester.timedDragFrom(
        handle.center,
        Offset(0, dy),
        const Duration(seconds: 1),
      ),
    );
    if (settle) await this.settle();
  }

  /// A finger pulls the sheet [dy] down from the middle of its content.
  Future<void> pullContent(double dy) async {
    await HarnessFinger.press(
      () => tester.timedDragFrom(
        sheetRect.center,
        Offset(0, dy),
        const Duration(seconds: 1),
      ),
    );
    await settle();
  }

  /// A quick flick of [dy] down by the handle.
  Future<void> flickDown(double dy) async {
    await HarnessFinger.press(
      () => tester.flingFrom(handle.center, Offset(0, dy), 1500),
    );
    await settle();
  }

  /// The system «Назад» of a phone (the engine's `popRoute`).
  Future<void> systemBack() async {
    await tester.binding.handlePopRoute();
    await settle();
  }
}
