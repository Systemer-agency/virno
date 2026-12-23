import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

/// The button in the corner of a phone page, as the page puts it.
Widget _corner(
  ValueNotifier<({bool extended, bool shown})> state,
  VoidCallback onPressed,
) => SizedBox(
  width: 390,
  height: 700,
  child: Stack(
    children: [
      Positioned(
        right: DsWorkspace.fabMargin,
        bottom: DsWorkspace.fabMargin,
        child: ValueListenableBuilder(
          valueListenable: state,
          builder: (context, s, _) => FloatingAction(
            label: 'Створити',
            extended: s.extended,
            shown: s.shown,
            onPressed: onPressed,
          ),
        ),
      ),
    ],
  ),
);

void main() {
  group('FloatingAction', () {
    testWidgets('a pill with the label, folded — a circle of '
        'DsWorkspace.fabHeight; the icon does not move', (tester) async {
      final state = ValueNotifier((extended: true, shown: true));
      addTearDown(state.dispose);
      var pressed = 0;
      final screen = await pumpComponent(
        tester,
        _corner(state, () => pressed++),
        window: const Size(390, 844),
      );
      final fab = screen.first(FloatingActionHarness.kind);
      expect(fab.isExtended, isTrue);
      expect(fab.buttonSize.height, DsWorkspace.fabHeight);
      expect(fab.buttonSize.width, greaterThan(DsWorkspace.fabHeight * 2));
      expect(fab, showsText('Створити'));
      final right = fab.buttonRect.right;

      await fab.touch();
      expect(pressed, 1);

      state.value = (extended: false, shown: true);
      await tester.pumpAndSettle();
      expect(fab.buttonSize, const Size.square(DsWorkspace.fabHeight));
      // It folds towards its corner.
      expect(fab.buttonRect.right, right);
      await fab.touch();
      expect(pressed, 2);

      state.value = (extended: true, shown: true);
      await tester.pumpAndSettle();
      expect(fab.buttonSize.width, greaterThan(DsWorkspace.fabHeight * 2));
    });

    testWidgets('hidden: below the edge, no taps', (tester) async {
      final state = ValueNotifier((extended: true, shown: true));
      addTearDown(state.dispose);
      var pressed = 0;
      final screen = await pumpComponent(
        tester,
        _corner(state, () => pressed++),
        window: const Size(390, 844),
      );
      final fab = screen.first(FloatingActionHarness.kind);
      state.value = (extended: true, shown: false);
      await tester.pumpAndSettle();
      expect(fab.isShown, isFalse);
      expect(fab.isVisible, isFalse);
      state.value = (extended: true, shown: true);
      await tester.pumpAndSettle();
      expect(fab.isVisible, isTrue);
      await fab.touch();
      expect(pressed, 1);
    });

    testWidgets('fewer motions: folds at once', (tester) async {
      final state = ValueNotifier((extended: true, shown: true));
      addTearDown(state.dispose);
      final screen = await pumpComponent(
        tester,
        MediaQuery(
          data: const MediaQueryData(disableAnimations: true),
          child: _corner(state, () {}),
        ),
        window: const Size(390, 844),
      );
      final fab = screen.first(FloatingActionHarness.kind);
      state.value = (extended: false, shown: true);
      await tester.pump();
      await tester.pump();
      expect(fab.buttonSize, const Size.square(DsWorkspace.fabHeight));
    });
  });
}
