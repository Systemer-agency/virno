import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/split_pane/split_pane.dart';

import '../../../harness_core/harness.dart';

/// `SplitPane`: two panes with a divider (drag, ↑↓, Enter collapses).
class SplitPaneHarness extends Harness {
  SplitPaneHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SplitPaneHarness>(
    'розділена панель',
    _isSplit,
    SplitPaneHarness.new,
  );

  static bool _isSplit(Widget w) => w is SplitPane;

  SplitPane get _pane => widgetAs<SplitPane>();
  SplitPaneState get _state => stateAs<SplitPaneState>();

  String get id => _pane.id;

  /// The share of the second pane.
  double get fraction => _state.fraction;

  bool get isCollapsed => _state.collapsed;

  /// The divider (key `splitDivider.<id>`).
  WidgetHarness get divider =>
      byKey(WidgetHarness.kind, ValueKey('splitDivider.${_pane.id}'));

  /// Clicks the divider, which takes the focus (↑↓ move it, Enter collapses the
  /// second pane).
  Future<void> focusDivider() => divider.tap();

  /// A double click on the divider: collapses or opens the second pane.
  Future<void> toggle() => divider.doubleTap();

  /// Drags the divider by [offset].
  Future<void> dragDivider(Offset offset) async {
    await tester.drag(divider.root, offset);
    await settle();
  }

  /// Drags the divider by [offset] with a finger, grabbing it [beside] its
  /// centre, within the band a finger grabs (`SplitPane.touchSlop`). The app is
  /// already in touch mode (from an earlier touch, [Harness.touch]): the band
  /// exists only for a finger.
  Future<void> dragWithFinger(
    Offset offset, {
    Offset beside = Offset.zero,
  }) async {
    await HarnessFinger.press(
      () => tester.dragFrom(divider.center + beside, offset),
    );
    await settle();
  }

  /// Drags with the test mouse from [beside] the divider's centre by [offset].
  Future<void> dragWithMouse(
    Offset offset, {
    Offset beside = Offset.zero,
  }) async {
    final mouse = await HarnessMouse.of(tester);
    await mouse.moveTo(divider.center + beside);
    await mouse.down(divider.center + beside);
    await mouse.moveBy(offset);
    await mouse.up();
    await settle();
  }

  /// The size of the first and the second pane.
  Size get firstSize => tester.getSize(find.byWidget(_pane.first));
  Size get secondSize => tester.getSize(find.byWidget(_pane.second));

  /// Whether the content of the second pane is there (folded and at rest
  /// it is not).
  bool get showsSecond => find.byWidget(_pane.second).evaluate().isNotEmpty;

  /// How visible the content of the second pane is now: `1` at rest, less
  /// while it opens or folds.
  double get secondOpacity => tester
      .widget<FadeTransition>(
        find
            .ancestor(
              of: find.byWidget(_pane.second),
              matching: find.byType(FadeTransition),
            )
            .first,
      )
      .opacity
      .value;
}
