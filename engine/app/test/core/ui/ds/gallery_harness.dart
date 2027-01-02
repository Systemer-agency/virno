// Lookups for the design-system gallery tests (`test/core/ui/ds/**`): a test's
// own keyed box, the style a `Text` widget requests, the icons of a component,
// the colour scheme above it, a drag, and [pumpComponent], which shows one bare
// component. The gallery pumps bare components, so these work on any harness.
// The barrel does not export them: the generic names (`countIcon`, `icons`)
// belong in `harness_core` once the feature harnesses drop their own copies.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_theme.dart';

/// One theme for every pump: two builds of it are not equal, so a page pumped
/// twice would run from one to the other, and its tiles after it.
final _theme = AppTheme.of(testThemeVariant);

/// Shows [child] alone, as the design-system tests view a single component:
/// with the suite's theme (`OBLIK_TEST_THEME`), in a scaffold, at the top left
/// corner of a [window]. [settle] waits for animations to end (`false` for a
/// component that spins). [shortcuts] replace the app's keys ([webShortcuts]:
/// the keys the app has in a browser). [builder] adds what the app has above
/// its pages and menus.
Future<ScreenHarness> pumpComponent(
  WidgetTester tester,
  Widget child, {
  Size window = const Size(1280, 700),
  ThemeData? theme,
  bool settle = true,
  Map<ShortcutActivator, Intent>? shortcuts,
  TransitionBuilder? builder,
}) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: theme ?? _theme,
      shortcuts: shortcuts,
      builder: builder,
      home: Scaffold(
        body: Align(alignment: Alignment.topLeft, child: child),
      ),
    ),
  );
  // A spinner never settles: then one frame is enough.
  if (settle) {
    await HarnessSettle.run(tester);
  } else {
    await tester.pump();
  }
  return ScreenHarness(tester);
}

/// The keys a Flutter app has in a browser (`WidgetsApp.defaultShortcuts`
/// on the web, which a test on the desktop does not get): the arrows
/// scroll, Enter activates only a button.
const webShortcuts = <ShortcutActivator, Intent>{
  SingleActivator(LogicalKeyboardKey.space): PrioritizedIntents(
    orderedIntents: [
      ActivateIntent(),
      ScrollIntent(
        direction: AxisDirection.down,
        type: ScrollIncrementType.page,
      ),
    ],
  ),
  SingleActivator(LogicalKeyboardKey.enter): ButtonActivateIntent(),
  SingleActivator(LogicalKeyboardKey.numpadEnter): ButtonActivateIntent(),
  SingleActivator(LogicalKeyboardKey.escape): DismissIntent(),
  SingleActivator(LogicalKeyboardKey.tab): NextFocusIntent(),
  SingleActivator(LogicalKeyboardKey.tab, shift: true): PreviousFocusIntent(),
  SingleActivator(LogicalKeyboardKey.arrowUp): ScrollIntent(
    direction: AxisDirection.up,
  ),
  SingleActivator(LogicalKeyboardKey.arrowDown): ScrollIntent(
    direction: AxisDirection.down,
  ),
  SingleActivator(LogicalKeyboardKey.arrowLeft): ScrollIntent(
    direction: AxisDirection.left,
  ),
  SingleActivator(LogicalKeyboardKey.arrowRight): ScrollIntent(
    direction: AxisDirection.right,
  ),
};

/// `Icon` widgets (a status icon, a sort arrow).
const iconKind = HarnessKind<WidgetHarness>(
  'значок',
  _isIcon,
  WidgetHarness.new,
);

bool _isIcon(Widget w) => w is Icon;

extension DsGalleryLookup on Harness {
  /// The gallery's own widget with [key] (a sample box, a keyed text).
  WidgetHarness box(Key key) => byKey(WidgetHarness.kind, key);

  /// The first widget of type [W] under the component.
  WidgetHarness firstOfType<W extends Widget>() =>
      first(WidgetHarness.ofType<W>());

  /// How many widgets of type [W] there are under the component.
  int countOfType<W extends Widget>() => count(WidgetHarness.ofType<W>());

  /// The style requested by the `Text` that shows exactly [text] (its own
  /// `style`, not merged with the inherited one).
  TextStyle? ownStyleOf(String text) {
    final t = where(
      WidgetHarness.ofType<Text>(),
      (h) => h.value == text,
      what: 'текст «$text»',
    );
    return t.widgetAs<Text>().style;
  }

  /// The `Icon` widgets under the component, in tree order.
  List<Icon> get icons => [for (final i in all(iconKind)) i.widgetAs<Icon>()];

  /// The component's only `Icon`; fails if there is none or more than one.
  Icon get singleIcon => single(iconKind).widgetAs<Icon>();

  /// The `Icon` showing [icon].
  Icon iconOf(IconData icon) => where(
    iconKind,
    (h) => h.widgetAs<Icon>().icon == icon,
    what: 'значок $icon',
  ).widgetAs<Icon>();

  /// The colour scheme of the theme over the component.
  ColorScheme get colorScheme => Theme.of(element).colorScheme;

  /// Drags the component by [offset] (a divider, a column edge) and
  /// settles.
  Future<void> dragBy(Offset offset) async {
    await tester.drag(root, offset);
    await settle();
  }
}
