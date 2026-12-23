import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

Future<void> _pump(WidgetTester tester, Widget child, {ThemeData? theme}) {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return tester.pumpWidget(
    MaterialApp(
      theme: theme ?? AppTheme.of(),
      home: Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(width: 900, child: child),
        ),
      ),
    ),
  );
}

void main() {
  group('StatusPill', () {
    testWidgets('a pill is filled with its tone and fits a grid row', (
      tester,
    ) async {
      await _pump(
        tester,
        const Row(
          children: [
            StatusPill(
              key: Key('pill'),
              tone: StatusTone.warning,
              icon: Icons.pause_circle_outline,
              label: 'Зупинено',
            ),
          ],
        ),
      );
      final pill = ScreenHarness(tester)
          .byKey(StatusPillHarness.kind, const Key('pill'));
      final scheme = pill.colorScheme;
      expect(pill.countOfType<DecoratedBox>(), 1);
      expect(pill.backgroundColor, scheme.toneContainer(StatusTone.warning));
      expect(
        pill.ownStyleOf('Зупинено')?.color,
        scheme.onToneContainer(StatusTone.warning),
      );
      expect(pill.size.height, lessThanOrEqualTo(DsSize.gridRow));
    });
  });
}
