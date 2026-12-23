// Tests `RowCardMotion`, how a row card comes, goes, opens and folds:
// * a new card grows in at its place, then reports that it is shown;
// * the card of a removed row fades and folds away, then reports that it is
//   gone;
// * a change of the card's height (when it expands) is animated;
// * with system animations off everything is in place immediately.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../gallery_harness.dart';
import 'row_card_motion_harness.dart';

Widget _card({
  bool appear = false,
  bool leave = false,
  double height = 42,
  VoidCallback? onShown,
  VoidCallback? onGone,
}) => SizedBox(
  width: 300,
  child: RowCardMotion(
    appear: appear,
    leave: leave,
    onShown: onShown,
    onGone: onGone,
    child: SizedBox(height: height, child: const Text('Стілець офісний')),
  ),
);

void main() {
  testWidgets('a new card grows in at its place, then it is shown', (
    tester,
  ) async {
    var shown = 0;
    final screen = await pumpComponent(
      tester,
      _card(appear: true, onShown: () => shown++),
      settle: false,
    );
    final card = screen.first(RowCardMotionHarness.kind);
    expect(card.presence, lessThan(1));
    await card.pump(const Duration(milliseconds: 100));
    expect(card.isMoving, isTrue);
    expect(card.height, greaterThan(0));
    expect(card.height, lessThan(42));
    await card.settle();
    expect(card.presence, 1);
    expect(card.height, 42);
    expect(shown, 1);
  });

  testWidgets('the card of a removed row folds away, then it is gone', (
    tester,
  ) async {
    var gone = 0;
    final screen = await pumpComponent(
      tester,
      _card(leave: true, onGone: () => gone++),
      settle: false,
    );
    final card = screen.first(RowCardMotionHarness.kind);
    await card.pump(const Duration(milliseconds: 100));
    expect(card.isMoving, isTrue);
    expect(card.height, lessThan(42));
    expect(gone, 0);
    await card.settle();
    expect(card.presence, 0);
    expect(card.height, 0);
    expect(gone, 1);
  });

  testWidgets('a card that expands grows to its new height smoothly', (
    tester,
  ) async {
    final height = ValueNotifier<double>(42);
    addTearDown(height.dispose);
    final screen = await pumpComponent(
      tester,
      ValueListenableBuilder<double>(
        valueListenable: height,
        builder: (context, h, _) => _card(height: h),
      ),
    );
    final card = screen.first(RowCardMotionHarness.kind);
    expect(card.height, 42);
    height.value = 300;
    await card.pump();
    await card.pump(const Duration(milliseconds: 100));
    expect(card.height, greaterThan(42));
    expect(card.height, lessThan(300));
    await card.settle();
    expect(card.height, 300);
  });

  testWidgets('without the animations of the system a card is in place at '
      'once and a removed one gone at once', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    var gone = 0;
    final screen = await pumpComponent(
      tester,
      Column(
        children: [
          _card(appear: true),
          _card(leave: true, onGone: () => gone++),
        ],
      ),
      settle: false,
    );
    await tester.pump();
    final cards = screen.all(RowCardMotionHarness.kind);
    expect(cards.first.presence, 1);
    expect(cards.first.isMoving, isFalse);
    expect(cards.last.presence, 0);
    expect(gone, 1);
  });
}
