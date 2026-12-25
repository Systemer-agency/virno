// The panel appears with a smooth, unhurried animation: the dock slides in from
// the right edge and slides back out, keeping its width on the way. With the
// panel beside the page, the page is laid out only once: narrower as soon as
// the panel starts coming in, and full-window again as soon as it leaves. The
// focus moves in once the motion ends, and nothing typed meanwhile is lost.
// With system animations off the panel is in place immediately. The module is
// «Тестова панель» (test/support/test_panel_module.dart).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/app_shell/shell_dock_area/shell_dock_area.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

const _key = LogicalKeyboardKey.keyL;

Future<TestApp> _pump(WidgetTester tester, Size window) => pumpApp(
  tester,
  standardRpc()..onValue('ui.prefs.set', {'values': <String, Object?>{}}),
  window: window,
  modules: withTestPanel(),
);

/// Half of the way in.
final _half = Duration(milliseconds: DsDuration.dockOpen.inMilliseconds ~/ 2);

void main() {
  setUp(testPanelText.clear);

  test('a panel travels, so it takes a little longer than a page, the way back '
      'shorter; the curve takes a fifth of the time to half of the way, not its first '
      'frames', () {
    expect(DsDuration.dockOpen, greaterThan(DsDuration.pageOpen));
    expect(DsDuration.dockOpen, lessThan(DsDuration.pageOpen * 1.5));
    expect(DsDuration.dockClose, lessThan(DsDuration.dockOpen));
    final curve = DsMotion.dockCurve;
    // Where the panel is at a quarter, a half and three quarters of the
    // time (Material 3 standard: 0,61 / 0,88 / 0,97).
    expect(curve.transform(0.25), inInclusiveRange(0.55, 0.66));
    expect(curve.transform(0.5), inInclusiveRange(0.85, 0.91));
    expect(curve.transform(0.75), inInclusiveRange(0.95, 0.99));
    // Half of the way: not before a sixth of the time (≈ 47 ms of 280);
    // the emphasized deceleration would put it at 0,06.
    expect(curve.transform(1 / 6), lessThan(0.5));
    // The way back mirrors the way in.
    expect(
      DsMotion.dockReverseCurve.transform(0.75),
      closeTo(1 - curve.transform(0.25), 1e-9),
    );
  });

  testWidgets('the panel on its way is where the curve says, at a quarter, '
      'a half and three quarters of the time', (tester) async {
    const window = Size(1440, 900);
    final app = await _pump(tester, window);
    final docks = app.shell.docks;
    await docks.pressKeyOnly(_key);
    await tester.pump();
    final ms = DsDuration.dockOpen.inMilliseconds;
    var at = 0;
    for (final share in const [0.25, 0.5, 0.75]) {
      final next = (ms * share).round();
      await tester.pump(Duration(milliseconds: next - at));
      at = next;
      final panel = docks.panel('test_panel').rect;
      final shown = (window.width - panel.left) / panel.width;
      expect(
        shown,
        closeTo(DsMotion.dockCurve.transform(share), 0.02),
        reason: 'at $share of the time',
      );
    }
    await docks.settle();
  });

  testWidgets('beside the page: the page makes room as the panel starts; '
      'the panel slides into it at its width; then the focus goes in with '
      'what was typed on the way', (tester) async {
    const window = Size(1440, 900);
    final app = await _pump(tester, window);
    final docks = app.shell.docks;
    final page = app.shell.topBar.rect.right;

    await docks.pressKeyOnly(_key);
    await tester.pump();
    await tester.pump(_half);
    expect(docks.isMoving, isTrue);
    final moving = docks.panel('test_panel').rect;
    final width = moving.width;
    // On its way: partly beyond the right edge, at its own width.
    expect(moving.left, greaterThan(window.width - width));
    expect(moving.left, lessThan(window.width));
    // The page made room immediately (it is laid out once); the panel has no
    // focus yet.
    expect(
      app.shell.topBar.rect.right,
      window.width - width - ShellDockArea.handleWidth,
    );
    expect(page, window.width);
    expect(docks.panelHasFocus, isFalse);
    await docks.typeOnly('ab');
    await tester.pump(_half);
    await docks.typeOnly('c');

    await docks.settle();
    expect(docks.isMoving, isFalse);
    final rest = docks.panel('test_panel').rect;
    expect(rest.width, width);
    expect(rest.right, window.width);
    // In place: the page where it went at the start.
    expect(app.shell.topBar.rect.right, docks.edge.rect.left);
    expect(docks.panelHasFocus, isTrue);
    expect(testPanelText.text, 'abc');
  });

  testWidgets('closing beside the page: the page takes the whole window at '
      'once, the panel leaves over it', (tester) async {
    const window = Size(1440, 900);
    final app = await _pump(tester, window);
    final docks = app.shell.docks;
    final page = app.shell.topBar.rect.right;
    await app.shell.keys.ctrlShift(_key);
    final width = docks.panel('test_panel').rect.width;
    expect(app.shell.topBar.rect.right, docks.edge.rect.left);

    await docks.pressKeyOnly(_key);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(docks.isMoving, isTrue);
    expect(docks.shownDock, isNull);
    expect(app.shell.topBar.rect.right, page);
    final leaving = docks.panel('test_panel').rect;
    expect(leaving.width, width);
    expect(leaving.left, greaterThan(window.width - width));

    await docks.settle();
    expect(docks.panel('test_panel').exists, isFalse);
    expect(app.shell.topBar.rect.right, page);
  });

  testWidgets('a phone: the panel covers the window coming in from the '
      'right, the scrim darkens with it', (tester) async {
    const window = Size(390, 844);
    final app = await _pump(tester, window);
    final docks = app.shell.docks;
    await docks.pressKeyOnly(_key);
    await tester.pump();
    await tester.pump(_half);
    expect(docks.isOverlay, isTrue);
    final moving = docks.panel('test_panel').rect;
    expect(moving.width, window.width);
    expect(moving.left, greaterThan(0));
    expect(docks.scrimOpacity, greaterThan(0));
    expect(docks.scrimOpacity, lessThan(0.32));
    await docks.settle();
    expect(docks.panel('test_panel').rect.left, 0);
    expect(docks.scrimOpacity, closeTo(0.32, 0.01));
    expect(docks.panelHasFocus, isTrue);
  });

  testWidgets('the animations of the system off: in place at once, the '
      'focus in it', (tester) async {
    tester.binding.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(
      tester.binding.platformDispatcher.clearAccessibilityFeaturesTestValue,
    );
    const window = Size(1440, 900);
    final app = await _pump(tester, window);
    final docks = app.shell.docks;
    final page = app.shell.topBar.rect.right;
    await docks.pressKeyOnly(_key);
    await tester.pump();
    expect(docks.isMoving, isFalse);
    final rest = docks.panel('test_panel').rect;
    expect(rest.right, window.width);
    expect(app.shell.topBar.rect.right, docks.edge.rect.left);
    await tester.pump();
    expect(docks.panelHasFocus, isTrue);
    // Closed: it disappears immediately.
    await docks.pressKeyOnly(_key);
    await tester.pump();
    expect(docks.panel('test_panel').exists, isFalse);
    expect(app.shell.topBar.rect.right, page);
  });

  testWidgets('kept open at the start: in place without motion', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc()..onValue('ui.prefs.set', {'values': <String, Object?>{}}),
      window: const Size(1440, 900),
      modules: withTestPanel(),
      store: {
        'session.period': '2026-03',
        'ui.pref.split.${ShellDockArea.prefId('test_panel')}':
            '{"f":0.25,"c":false}',
      },
    );
    expect(app.shell.docks.shownDock, 'test_panel');
    expect(app.shell.docks.isMoving, isFalse);
  });
}
