import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

Future<void> _pump(WidgetTester tester, Widget child) {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(body: child),
    ),
  );
}

void main() {
  group('tabs', () {
    testWidgets('AppSegmented: key on the SegmentedButton, no check mark', (
      tester,
    ) async {
      var value = 'a';
      await _pump(
        tester,
        StatefulBuilder(
          builder: (context, setState) => Align(
            alignment: Alignment.topLeft,
            child: AppSegmented<String>(
              key: const Key('mode'),
              segments: const [
                AppSegment('a', 'Усі', key: Key('mode-a')),
                AppSegment('b', 'Чернетки', key: Key('mode-b')),
              ],
              selected: value,
              onChanged: (v) => setState(() => value = v),
            ),
          ),
        ),
      );
      final screen = ScreenHarness(tester);
      final mode = screen.byKey(AppSegmentedHarness.kind, const Key('mode'));
      // The key is on the SegmentedButton itself.
      expect(
        screen.box(const Key('mode')).element.widget,
        isA<SegmentedButton<String>>(),
      );
      expect(mode.showsSelectedIcon, isFalse);
      expect(mode.height, DsSize.button);
      await screen.box(const Key('mode-b')).tap();
      expect(value, 'b');
    });

    testWidgets('AppSegmented under a finger: a target of DsSize.touchTarget '
        'high around the same switch; with the mouse — DsSize.button', (
      tester,
    ) async {
      var value = 'a';
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        InputModeScope(
          child: MaterialApp(
            theme: AppTheme.of(),
            home: Scaffold(
              body: StatefulBuilder(
                builder: (context, setState) => Align(
                  alignment: Alignment.topLeft,
                  child: AppSegmented<String>(
                    key: const Key('mode'),
                    segments: const [
                      AppSegment('a', 'Мої', key: Key('mode-a')),
                      AppSegment('b', 'Усі', key: Key('mode-b')),
                    ],
                    selected: value,
                    onChanged: (v) => setState(() => value = v),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      final screen = ScreenHarness(tester);
      final mode = screen.byKey(AppSegmentedHarness.kind, const Key('mode'));
      expect(mode.height, DsSize.button);
      await screen.box(const Key('mode-b')).touch();
      expect(value, 'b');
      expect(mode.height, greaterThanOrEqualTo(DsSize.touchTarget));
      await screen.box(const Key('mode-a')).click();
      expect(value, 'a');
      expect(mode.height, DsSize.button);
    });
  });
}
