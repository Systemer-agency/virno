import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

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
  group('BusyBar', () {
    testWidgets('reserves its height busy or not', (tester) async {
      Widget page(bool busy) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          BusyBar(key: const Key('bar'), busy: busy),
          const Text('Зміст', key: Key('content')),
        ],
      );
      final screen = ScreenHarness(tester);
      final bar = screen.byKey(BusyBarHarness.kind, const Key('bar'));
      final content = screen.box(const Key('content'));
      await _pump(tester, page(false));
      final idle = content.rect.topLeft;
      expect(bar.size.height, 2);
      expect(screen.countOfType<LinearProgressIndicator>(), 0);

      await _pump(tester, page(true));
      expect(screen.countOfType<LinearProgressIndicator>(), 1);
      expect(bar.size.height, 2);
      expect(content.rect.topLeft, idle);
    });
  });
}
