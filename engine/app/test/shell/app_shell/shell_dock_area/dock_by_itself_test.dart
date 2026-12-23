// Tests a dock that opens by itself (`ShellDock.start`, `DockStart`): only
// beside the page, in a window wide enough for it, on a device whose main
// pointer is not a finger, once its module is ready. It takes no focus and asks
// nothing of the page; what the user says of it is kept in the browser, not in
// `ui.prefs`; once closed, it never opens by itself again. A dock without
// `start` is unaffected. The module is «Тестова панель»
// (test/support/test_panel_module.dart); its module says when it is ready.
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/actions/page_back_keys/back_layers.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/core/ui_prefs.dart';
import 'package:oblik/shell/app_shell/shell_dock_area/shell_dock_area.dart';
import 'package:oblik/shell/app_shell/shell_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

const _from = 1280.0;
const _start = DockStart(opensFrom: _from);
const _wide = Size(1440, 900);
const _key = LogicalKeyboardKey.keyL;

final _browserKey = ShellDockArea.browserKey(
  'test_panel',
  Uri.parse(testServer).toString(),
);

/// What the panel's module says; a test changes it while the app runs.
class _Says extends Notifier<DockStart?> {
  _Says(this.first);

  final DockStart? first;

  @override
  DockStart? build() => first;

  // ignore: use_setters_to_change_properties
  void say(DockStart? start) => state = start;
}

final class _Opened {
  _Opened(this.app, this.rpc, this.says);

  final TestApp app;
  final FakeRpc rpc;
  final NotifierProvider<_Says, DockStart?> says;

  ShellDockAreaHarness get docks => app.shell.docks;

  /// The panel is on the screen.
  bool get shown => docks.shownDock == 'test_panel';

  /// What the browser keeps of the panel: `{"f": …, "c": …}`.
  Map<String, Object?>? get kept => switch (app.store.getString(_browserKey)) {
    final raw? => jsonDecode(raw) as Map<String, Object?>,
    null => null,
  };

  /// The keys of the docks written into the database.
  Iterable<String> get writtenToBase => [
    for (final p in rpc.paramsOf('ui.prefs.set'))
      if (jsonEncode(p) case final sent when sent.contains('shell.dock')) sent,
  ];

  Future<void> resize(Size window) async {
    app.tester.view.physicalSize = window;
    await app.tester.pumpAndSettle();
  }

  Future<void> say(DockStart? start) async {
    app.container.read(says.notifier).say(start);
    await app.tester.pumpAndSettle();
  }
}

Future<_Opened> _pump(
  WidgetTester tester, {
  Size window = _wide,
  DockStart? start = _start,
  Map<String, String> store = const {},
  Map<String, Object?> prefs = const {},
  InputMode device = InputMode.pointer,
}) async {
  InputMode.debugInitial = device;
  addTearDown(() => InputMode.debugInitial = null);
  final says = NotifierProvider<_Says, DockStart?>(() => _Says(start));
  final rpc = standardRpc()
    ..onValue('ui.prefs.get', {'values': prefs})
    ..onValue('ui.prefs.set', {'values': <String, Object?>{}});
  final app = await pumpApp(
    tester,
    rpc,
    window: window,
    store: {'session.period': '2026-03', ...store},
    modules: withTestPanel(
      dock: testPanelStarting(Provider<DockStart?>((ref) => ref.watch(says))),
    ),
  );
  return _Opened(app, rpc, says);
}

void main() {
  setUp(testPanelText.clear);

  group('when it opens by itself', () {
    for (final (window, shown) in const [
      (Size(1279, 800), false),
      (Size(1280, 700), true),
      (Size(1440, 900), true),
      (Size(1920, 1080), true),
      // A phone on its side: a compact window, a panel would cover the page.
      (Size(1300, 430), false),
      // A phone and a tablet by their size.
      (Size(390, 844), false),
      (Size(820, 1180), false),
    ]) {
      testWidgets('${window.width.toInt()} × ${window.height.toInt()}: '
          '${shown ? 'beside the page' : 'closed'}', (tester) async {
        final o = await _pump(tester, window: window);
        expect(o.shown, shown);
        expect(o.docks.scrim.exists, isFalse);
        if (shown) {
          expect(o.docks.isOverlay, isFalse);
          expect(
            o.app.shell.topBar.rect.right,
            o.docks.panel('test_panel').rect.left - ShellDockArea.handleWidth,
          );
        } else {
          expect(o.app.shell.topBar.rect.right, window.width);
        }
      });
    }

    testWidgets('the main pointer is a finger (a tablet on its side, 1366 '
        'wide): closed; its key opens it', (tester) async {
      final o = await _pump(
        tester,
        window: const Size(1366, 1024),
        device: InputMode.touch,
      );
      expect(o.shown, isFalse);
      await o.app.shell.keys.ctrlShift(_key);
      expect(o.shown, isTrue);
      expect(o.docks.panelHasFocus, isTrue);
    });

    testWidgets('a wide threshold and a panel that does not fit beside the '
        'page: never over it', (tester) async {
      final o = await _pump(
        tester,
        window: const Size(1000, 800),
        start: const DockStart(opensFrom: 600),
      );
      expect(o.docks.isOverlay, isTrue);
      expect(o.shown, isFalse);
      expect(o.docks.scrim.exists, isFalse);
    });

    testWidgets('the module is not ready: closed, nothing on the screen; '
        'ready — it comes in, without the focus', (tester) async {
      final o = await _pump(
        tester,
        start: const DockStart(opensFrom: _from, ready: false),
      );
      expect(o.shown, isFalse);
      o.app.container.read(o.says.notifier).say(_start);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      expect(o.docks.isMoving, isTrue);
      await tester.pumpAndSettle();
      expect(o.shown, isTrue);
      expect(o.docks.panelHasFocus, isFalse);
    });

    testWidgets('ready only after the person opened and closed it: it stays '
        'closed', (tester) async {
      final o = await _pump(
        tester,
        start: const DockStart(opensFrom: _from, ready: false),
      );
      await o.app.shell.keys.ctrlShift(_key);
      expect(o.shown, isTrue);
      await o.docks.closeButton('test_panel').tap();
      await o.say(_start);
      expect(o.shown, isFalse);
    });

    testWidgets('the module stops to be ready while the panel is open: the '
        'panel stays, it tells of it itself', (tester) async {
      final o = await _pump(tester);
      await o.say(const DockStart(opensFrom: _from, ready: false));
      expect(o.shown, isTrue);
    });
  });

  group('the page under the hands of the person', () {
    testWidgets('no focus, no layer of «назад», nothing kept; Esc and typing '
        'stay in the page; its key takes the keyboard into it', (tester) async {
      final o = await _pump(tester);
      expect(o.shown, isTrue);
      expect(o.docks.panelHasFocus, isFalse);
      expect(BackLayers.any, isFalse);
      expect(o.kept, isNull);

      await o.app.shell.typeText('абв');
      expect(testPanelText.text, isEmpty);
      await o.app.shell.keys.press(LogicalKeyboardKey.escape);
      expect(o.shown, isTrue);
      expect(o.docks.panelHasFocus, isFalse);

      await o.app.shell.keys.ctrlShift(_key);
      expect(o.docks.panelHasFocus, isTrue);
      await o.app.shell.typeText('питання');
      expect(testPanelText.text, 'питання');
      await o.app.shell.keys.press(LogicalKeyboardKey.escape);
      expect(o.docks.panelHasFocus, isFalse);
      expect(o.shown, isTrue);
    });

    testWidgets('a live resize: with no room it is not on the screen, never '
        'over the page; wider again — there', (tester) async {
      final o = await _pump(tester);
      await o.resize(const Size(1200, 800));
      expect(o.shown, isFalse);
      expect(o.app.shell.topBar.rect.right, 1200);
      await o.resize(const Size(760, 700));
      expect(o.shown, isFalse);
      expect(o.docks.scrim.exists, isFalse);
      expect(BackLayers.any, isFalse);
      await o.resize(const Size(1280, 700));
      expect(o.shown, isTrue);
      expect(o.docks.isOverlay, isFalse);
      expect(o.kept, isNull);
    });

    testWidgets('its key where it has no room: over the page, as any panel; '
        'its key again closes it', (tester) async {
      final o = await _pump(tester);
      await o.resize(const Size(760, 700));
      await o.app.shell.keys.ctrlShift(_key);
      expect(o.shown, isTrue);
      expect(o.docks.isOverlay, isTrue);
      expect(o.docks.panelHasFocus, isTrue);
      await o.docks.tapScrim();
      expect(o.shown, isFalse);
      await o.resize(_wide);
      expect(o.shown, isFalse);
    });

    testWidgets('the person works in it, then the window narrows: over the '
        'page, as a panel they opened', (tester) async {
      final o = await _pump(tester);
      await o.docks
          .byKey(TextFieldHarness.kind, const Key('test-panel-input'))
          .tap();
      await o.app.shell.typeText('набране');
      await o.resize(const Size(760, 700));
      expect(o.shown, isTrue);
      expect(o.docks.isOverlay, isTrue);
      expect(testPanelText.text, 'набране');
    });
  });

  group('what the person says of it is kept in the browser', () {
    testWidgets('closed: nothing into the base; closed after a reload, and '
        'when the prefs of the base go (another base, the night)', (
      tester,
    ) async {
      var o = await _pump(tester);
      await o.docks.closeButton('test_panel').tap();
      expect(o.shown, isFalse);
      expect(o.kept, containsPair('c', true));
      expect(o.writtenToBase, isEmpty);
      final kept = o.app.store.getString(_browserKey)!;

      // Not among the preferences of the database, which another database
      // forgets (`forgetLayoutPrefs`).
      expect(_browserKey, isNot(startsWith(LayoutPrefs.cachePrefix)));

      o = await _pump(tester, store: {_browserKey: kept});
      expect(o.shown, isFalse);
      await o.say(const DockStart(opensFrom: _from, ready: false));
      await o.say(_start);
      expect(o.shown, isFalse);
      // Its key opens it, as always, and it is open after the next reload.
      await o.app.shell.keys.ctrlShift(_key);
      expect(o.shown, isTrue);
      expect(o.kept, containsPair('c', false));
      expect(o.writtenToBase, isEmpty);
    });

    testWidgets('its width: dragged with the mouse, kept in the browser, the '
        'same after a reload', (tester) async {
      var o = await _pump(tester);
      await o.docks.dragEdge(const Offset(-80, 0));
      final width = o.docks.panel('test_panel').rect.width;
      expect(width, greaterThan(ShellDockArea.initialWidth + 60));
      expect(o.kept, containsPair('c', false));
      expect(o.writtenToBase, isEmpty);
      final kept = o.app.store.getString(_browserKey)!;

      o = await _pump(tester, store: {_browserKey: kept});
      expect(o.shown, isTrue);
      expect(o.docks.panelHasFocus, isFalse);
      expect(
        o.docks.panel('test_panel').rect.width,
        moreOrLessEquals(width, epsilon: 1),
      );
    });

    testWidgets('opened by the person on a tablet: open after a reload where '
        'it fits beside the page', (tester) async {
      final o = await _pump(
        tester,
        window: const Size(1180, 820),
        device: InputMode.touch,
        store: {_browserKey: '{"f":0.3,"c":false}'},
      );
      expect(o.shown, isTrue);
      expect(o.docks.isOverlay, isFalse);
    });

    testWidgets('what another person with this login keeps in the base does '
        'not matter: neither closed nor open', (tester) async {
      final o = await _pump(
        tester,
        prefs: {
          'split.shell.dock.test_panel': {'f': 0.4, 'c': true},
        },
      );
      expect(o.shown, isTrue);
      expect(
        o.docks.panel('test_panel').rect.width,
        ShellDockArea.initialWidth,
      );
    });

    testWidgets('a value of the browser that does not read: as nothing kept', (
      tester,
    ) async {
      final o = await _pump(tester, store: {_browserKey: '{"f":'});
      expect(o.shown, isTrue);
    });
  });

  testWidgets('the module says nothing (`null`): as a dock without `start` — '
      'closed, its state in `ui.prefs`, nothing in the browser of its own', (
    tester,
  ) async {
    final o = await _pump(tester, start: null);
    expect(o.shown, isFalse);
    await o.app.shell.keys.ctrlShift(_key);
    await o.docks.waitForSave();
    expect(o.shown, isTrue);
    expect(o.kept, isNull);
    expect(o.writtenToBase, isNotEmpty);
  });
}
