// The module docks at the right edge of the window (`ShellDockArea`, slot
// `shell.dock`): nothing without a module that adds one; beside the page at its
// full height, with a width the user changes and that is kept; over the page on
// a phone and in a narrow area; and the dock keys. The module is the test one,
// «Тестова панель» (test/support/test_panel_module.dart).
import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/slot.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart'
    show refKeepsTypedKeys;
import 'package:oblik/shell/app_shell/app_shell.dart';
import 'package:oblik/core/ui/actions/page_back_keys/back_history.dart';
import 'package:oblik/shell/app_shell/shell_dock_area/shell_dock_area.dart';
import 'package:oblik/shell/app_shell/shell_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../core/ui/pages_focus_scope/pages_focus_scope_harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

const _stored = 'ui.pref.split.shell.dock.test_panel';

FakeRpc _rpc() =>
    standardRpc()..onValue('ui.prefs.set', {'values': <String, Object?>{}});

Future<TestApp> _pump(
  WidgetTester tester, {
  Size window = const Size(1440, 900),
  String location = '/',
  Map<String, String> store = const {'session.period': '2026-03'},
  FakeRpc? rpc,
  List<Contribution> extra = const [],
}) => pumpApp(
  tester,
  rpc ?? _rpc(),
  location: location,
  window: window,
  store: store,
  modules: withTestPanel(extra: extra),
  pinnedMenu: true,
);

/// Ctrl+Shift+L, the key of «Тестова панель».
Future<void> _openByKey(TestApp app) =>
    app.shell.keys.ctrlShift(LogicalKeyboardKey.keyL);

/// The stored state of «Тестова панель»: `{"f": …, "c": …}`.
Map<String, Object?> _storedOf(TestApp app) =>
    jsonDecode(app.store.getString(_stored)!) as Map<String, Object?>;

void main() {
  setUp(testPanelText.clear);

  group('without a module that adds a dock', () {
    testWidgets('the shell has no area of docks and no action on the bar', (
      tester,
    ) async {
      final app = await pumpApp(tester, standardRpc(), modules: withoutDocks);
      expect(app.shell.hasDockArea, isFalse);
      expect(app.screen.has(ShellDockAreaHarness.kind), isFalse);
      expect(app.shell.topBarActionKeys, isEmpty);
      // The keys of a dock do nothing.
      await _openByKey(app);
      expect(app.shell.hasDockArea, isFalse);
    });

    testWidgets('with the module the area is there, its dock closed', (
      tester,
    ) async {
      final app = await _pump(tester);
      final ShellDockAreaHarness docks = app.shell.docks;
      expect(docks.openDock, isNull);
      expect(docks.panel('test_panel').exists, isFalse);
    });
  });

  group('beside the page', () {
    testWidgets('a closed dock takes no room: the top bar is as wide as '
        'without the module', (tester) async {
      final plain = await pumpApp(
        tester,
        standardRpc(),
        window: const Size(1440, 900),
        pinnedMenu: true,
        modules: withoutDocks,
      );
      final without = plain.shell.topBar.rect;
      final app = await _pump(tester);
      expect(app.shell.docks.shownDock, isNull);
      expect(app.shell.topBar.rect, without);
      // Only the button of the action is new on the bar.
      expect(app.shell.topBarActionKeys, ['top-bar-test_panel']);
    });

    testWidgets('its key opens it over the whole height at the right edge; '
        'the page gives its width; the focus is in the panel', (tester) async {
      final app = await _pump(tester);
      expect(app.shell.sideNavigation.rect.width, SideNavigation.wideWidth);
      await _openByKey(app);
      final docks = app.shell.docks;
      expect(docks.shownDock, 'test_panel');
      expect(docks.isOverlay, isFalse);
      final panel = docks.panel('test_panel').rect;
      expect(panel.top, 0);
      expect(panel.bottom, 900);
      expect(panel.right, 1440);
      expect(panel.width, ShellDockArea.initialWidth);
      // The menu and the page lay out as in a window narrower by the panel:
      // 1440 − 366 < 1100, so the menu keeps its icons only.
      expect(app.shell.sideNavigation.rect.width, SideNavigation.railWidth);
      // The page and its top bar end where the edge of the panel begins.
      final bar = app.shell.topBar.rect;
      expect(
        bar.right,
        moreOrLessEquals(1440 - panel.width - ShellDockArea.handleWidth),
      );
      expect(docks.panelHasFocus, isTrue);
      // The focus is on the first field of the content: typing goes there.
      await app.shell.typeText('питання');
      expect(testPanelText.text, 'питання');
      expect(docks.panel('test_panel').hasText('Тестова панель'), isTrue);
    });

    testWidgets('Esc in the panel gives the focus back to the form; the form '
        'stays open with what is typed, the panel stays', (tester) async {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      final app = await _pump(
        tester,
        rpc: rpc,
        location: '/documents/new/trade.sales_invoice',
      );
      final form = app.documentForm;
      await form.comment.focus();
      await form.comment.typeText('коментар');
      await _openByKey(app);
      expect(app.shell.docks.panelHasFocus, isTrue);
      await app.shell.keys.escape();
      expect(app.documentForm.exists, isTrue);
      expect(app.documentForm.comment.hasFocus, isTrue);
      expect(app.documentForm.comment.text, 'коментар');
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(app.location, '/documents/new/trade.sales_invoice');
    });

    testWidgets('Alt+← in the panel does not take the page back', (
      tester,
    ) async {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      final app = await _pump(
        tester,
        rpc: rpc,
        location: '/documents/new/trade.sales_invoice',
      );
      await _openByKey(app);
      await app.shell.keys.back();
      expect(app.documentForm.exists, isTrue);
      expect(app.location, '/documents/new/trade.sales_invoice');
    });

    testWidgets('its key in the open panel closes it; the focus goes back', (
      tester,
    ) async {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      final app = await _pump(
        tester,
        rpc: rpc,
        location: '/documents/new/trade.sales_invoice',
      );
      await app.documentForm.comment.focus();
      await _openByKey(app);
      await _openByKey(app);
      expect(app.shell.docks.shownDock, isNull);
      expect(app.documentForm.comment.hasFocus, isTrue);
      expect(_storedOf(app)['c'], isTrue);
    });

    testWidgets('the page the keyboard came back to is gone (another address): '
        'the keyboard into the panel again throws nothing', (tester) async {
      final app = await _pump(tester);
      // A screen opened over the page (as the way in of a link does).
      unawaited(app.router.push('/documents?type=trade.sales_invoice'));
      await app.shell.settle();
      await app.journal.focus();
      await _openByKey(app);
      // Back to the journal: the shell remembers where the keyboard was.
      await app.shell.keys.escape();
      expect(app.shell.docks.panelHasFocus, isFalse);
      // The journal is gone. Tab from the new page («Головна»: the focus of the
      // pages stays in the pages, `PagesFocusScope`) takes the keyboard round,
      // through its stops, back into the panel.
      await app.typeAddress('/');
      // The keyboard is in the pages: not lost and not thrown into the panel.
      expect(
        ScreenHarness(tester)
            .single(PagesFocusScopeHarness.kind)
            .pagesHaveFocus,
        isTrue,
      );
      expect(app.shell.docks.panelHasFocus, isFalse);
      var reached = false;
      for (var i = 0; i < 40 && !reached; i++) {
        await app.shell.keys.tab();
        reached = app.shell.docks.panelHasFocus;
      }
      expect(reached, isTrue);
      expect(app.shell.docks.shownDock, 'test_panel');
    });

    testWidgets('its key with the focus on the page puts the focus in the '
        'open panel; the button of the bar opens and closes it', (
      tester,
    ) async {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      final app = await _pump(
        tester,
        rpc: rpc,
        location: '/documents/new/trade.sales_invoice',
      );
      final button = app.shell.topBarAction('test_panel');
      expect(button.tooltip, 'Тестова панель (Ctrl+Shift+L)');
      await button.tap();
      expect(app.shell.docks.shownDock, 'test_panel');
      await app.documentForm.comment.focus();
      expect(app.shell.docks.panelHasFocus, isFalse);
      await _openByKey(app);
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(app.shell.docks.panelHasFocus, isTrue);
      await app.shell.topBarAction('test_panel').tap();
      expect(app.shell.docks.shownDock, isNull);
    });

    testWidgets('«Закрити панель» closes it', (tester) async {
      final app = await _pump(tester);
      await _openByKey(app);
      final close = app.shell.docks.closeButton('test_panel');
      expect(close.tooltip, 'Закрити панель (Ctrl+Shift+L)');
      await close.tap();
      expect(app.shell.docks.shownDock, isNull);
    });

    testWidgets('the person drags the edge and presses the keys; the width '
        'is kept in ui.prefs', (tester) async {
      final rpc = _rpc();
      final app = await _pump(tester, rpc: rpc);
      await _openByKey(app);
      final docks = app.shell.docks;
      final area = docks.areaRect.width;
      final width = docks.panel('test_panel').rect.width;
      await docks.dragEdge(const Offset(-100, 0));
      expect(
        docks.panel('test_panel').rect.width,
        moreOrLessEquals(width + 100, epsilon: 1),
      );
      final dragged = docks.panel('test_panel').rect.width;
      expect(_storedOf(app)['c'], isFalse);
      expect(
        (_storedOf(app)['f']! as num).toDouble(),
        moreOrLessEquals(dragged / area, epsilon: 0.002),
      );
      final sent = rpc.lastParams('ui.prefs.set')['values'] as Map;
      expect(sent.keys, ['split.shell.dock.test_panel']);
      // Alt+Shift+← from the field of the panel: 5 % of the area wider.
      await app.shell.keys.altShift(LogicalKeyboardKey.arrowLeft);
      expect(
        docks.panel('test_panel').rect.width,
        moreOrLessEquals(dragged + 0.05 * area, epsilon: 1),
      );
      // The edge focused by a click: → narrower.
      await docks.focusEdge();
      await docks.edge.press(LogicalKeyboardKey.arrowRight);
      expect(
        docks.panel('test_panel').rect.width,
        moreOrLessEquals(dragged, epsilon: 1),
      );
      await docks.waitForSave();
      expect(
        (_storedOf(app)['f']! as num).toDouble(),
        moreOrLessEquals(dragged / area, epsilon: 0.002),
      );
    });

    testWidgets('a width is written once it is still, and only a new one: '
        'six quick keys — one write; at its bound — none', (tester) async {
      final rpc = _rpc();
      final app = await _pump(tester, rpc: rpc);
      await _openByKey(app);
      final opened = rpc.count('ui.prefs.set');
      final docks = app.shell.docks;
      await docks.widerQuickly(2);
      // Not yet: the width is still changing.
      expect(rpc.count('ui.prefs.set'), opened);
      await docks.widerQuickly(4);
      await docks.waitForSave();
      expect(rpc.count('ui.prefs.set'), opened + 1);
      // The widest panel: 1440 − 840 − 6.
      expect(docks.panel('test_panel').rect.width, 594);
      await docks.widerQuickly(3);
      await docks.waitForSave();
      expect(rpc.count('ui.prefs.set'), opened + 1);
      // Closing the panel with the key writes the state once.
      await _openByKey(app);
      expect(rpc.count('ui.prefs.set'), opened + 2);
    });

    testWidgets('the width stays between its minimum and what leaves the '
        'page its minimum', (tester) async {
      final app = await _pump(tester);
      await _openByKey(app);
      final docks = app.shell.docks;
      final area = docks.areaRect.width;
      await docks.dragEdge(const Offset(400, 0));
      expect(docks.panel('test_panel').rect.width, ShellDockArea.minWidth);
      await docks.dragEdge(const Offset(-2000, 0));
      expect(
        docks.panel('test_panel').rect.width,
        moreOrLessEquals(
          area - ShellDockArea.minMain - ShellDockArea.handleWidth,
        ),
      );
    });

    testWidgets('kept open: after a start the panel is open at its share', (
      tester,
    ) async {
      final app = await _pump(
        tester,
        store: {
          'session.period': '2026-03',
          _stored: jsonEncode({'f': 0.4, 'c': false}),
        },
      );
      final docks = app.shell.docks;
      expect(docks.shownDock, 'test_panel');
      expect(
        docks.panel('test_panel').rect.width,
        moreOrLessEquals(0.4 * docks.areaRect.width, epsilon: 1),
      );
      // A panel open at the start does not take the focus from the page.
      expect(docks.panelHasFocus, isFalse);
    });

    testWidgets('kept open: a form opened at the start keeps its focus', (
      tester,
    ) async {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      final app = await _pump(
        tester,
        rpc: rpc,
        location: '/documents/new/trade.sales_invoice',
        store: {
          'session.period': '2026-03',
          _stored: jsonEncode({'f': 0.3, 'c': false}),
        },
      );
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(app.shell.docks.panelHasFocus, isFalse);
      expect(app.documentForm.hasFocus, isTrue);
    });

    testWidgets('two docks: one open at a time', (tester) async {
      final app = await _pump(tester, extra: [shellDock.add(otherTestPanel)]);
      await _openByKey(app);
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      final docks = app.shell.docks;
      expect(docks.shownDock, 'other_test_panel');
      expect(docks.panel('test_panel').exists, isFalse);
      expect(docks.panel('other_test_panel').exists, isTrue);
      expect(_storedOf(app)['c'], isTrue);
    });
  });

  group('the size of the window', () {
    for (final size in const [
      Size(1280, 700),
      Size(1440, 900),
      Size(1920, 1080),
      Size(2560, 1440),
    ]) {
      testWidgets('${size.width.toInt()}×${size.height.toInt()}: the panel '
          'at the right edge over the whole height, the page beside it', (
        tester,
      ) async {
        final app = await _pump(tester, window: size);
        await _openByKey(app);
        final docks = app.shell.docks;
        expect(docks.isOverlay, isFalse);
        final panel = docks.panel('test_panel').rect;
        expect(panel.right, size.width);
        expect(panel.height, size.height);
        final bar = app.shell.topBar.rect;
        expect(
          bar.right,
          moreOrLessEquals(panel.left - ShellDockArea.handleWidth),
        );
        // No empty strip: the menu from the left edge, the page up to the
        // edge of the panel, all of them as high as the window.
        expect(app.shell.sideNavigation.rect.left, 0);
        expect(app.shell.sideNavigation.rect.height, size.height);
        expect(bar.left, app.shell.sideNavigation.rect.right);
      });
    }

    testWidgets('a live resize: the page and the panel follow; too narrow — '
        'the open panel stands over the page; wider again — beside it', (
      tester,
    ) async {
      final app = await _pump(tester, window: const Size(1920, 1080));
      await _openByKey(app);
      await app.shell.typeText('набране');
      tester.view.physicalSize = const Size(1280, 700);
      await tester.pumpAndSettle();
      var docks = app.shell.docks;
      expect(docks.isOverlay, isFalse);
      expect(docks.panel('test_panel').rect.right, 1280);
      tester.view.physicalSize = const Size(760, 700);
      await tester.pumpAndSettle();
      docks = app.shell.docks;
      expect(docks.isOverlay, isTrue);
      expect(docks.shownDock, 'test_panel');
      expect(docks.scrim.exists, isTrue);
      expect(docks.edge.exists, isFalse);
      // The content kept its state across the change of the place.
      expect(testPanelText.text, 'набране');
      tester.view.physicalSize = const Size(1440, 900);
      await tester.pumpAndSettle();
      docks = app.shell.docks;
      expect(docks.isOverlay, isFalse);
      expect(docks.scrim.exists, isFalse);
      expect(testPanelText.text, 'набране');
    });

    testWidgets('the panel keeps its share of the window, as after a reload', (
      tester,
    ) async {
      final app = await _pump(tester);
      await _openByKey(app);
      // Opened for the first time: 360 of 1440, so the share 0.25 is kept.
      expect(
        (_storedOf(app)['f']! as num).toDouble(),
        moreOrLessEquals(0.25, epsilon: 0.001),
      );
      tester.view.physicalSize = const Size(1920, 1080);
      await tester.pumpAndSettle();
      expect(
        app.shell.docks.panel('test_panel').rect.width,
        moreOrLessEquals(480, epsilon: 1),
      );
    });

    testWidgets('over the page: a tap on the scrim closes it', (tester) async {
      final app = await _pump(tester, window: const Size(760, 700));
      await _openByKey(app);
      final docks = app.shell.docks;
      expect(docks.isOverlay, isTrue);
      expect(docks.panelHasFocus, isTrue);
      expect(docks.panel('test_panel').rect.width, ShellDockArea.overlayWidth);
      await docks.tapScrim();
      expect(app.shell.docks.shownDock, isNull);
    });
  });

  group('the window of a phone', () {
    testWidgets(
      '«⋮» with the module is as without it: the button of the dock is on the bar',
      (tester) async {
        final plain = await pumpApp(
          tester,
          standardRpc(),
          window: const Size(390, 844),
          modules: withoutDocks,
        );
        final before = (await plain.shell.openAppMenu()).labels;
        final app = await _pump(tester, window: const Size(390, 844));
        final menu = await app.shell.openAppMenu();
        expect(menu.labels, before);
        expect(menu.labels.where((l) => l.contains('Тестова панель')), isEmpty);
      },
    );

    testWidgets('the button is on the bar; the panel covers the window with '
        '«←» at the start of its header; «←» and Esc close it', (tester) async {
      final app = await _pump(tester, window: const Size(390, 844));
      expect(app.shell.topBarActionKeys, ['top-bar-test_panel']);
      await app.shell.topBarAction('test_panel').tap();
      final docks = app.shell.docks;
      expect(docks.shownDock, 'test_panel');
      expect(docks.isOverlay, isTrue);
      expect(docks.panel('test_panel').rect.width, 390);
      expect(docks.panel('test_panel').rect.height, 844);
      final back = docks.closeButton('test_panel');
      expect(back.tooltip, 'Закрити панель (Ctrl+Shift+L)');
      expect(
        back.rect.right,
        lessThan(docks.headerMark('test_panel').rect.left),
      );
      await back.tap();
      expect(app.shell.docks.shownDock, isNull);
      await app.shell.topBarAction('test_panel').tap();
      await app.shell.docks.panel('test_panel').focus();
      await app.shell.keys.escape();
      expect(app.shell.docks.shownDock, isNull);
    });

    testWidgets('the system «назад» closes the panel over the form, the form '
        'stays', (tester) async {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      final app = await _pump(
        tester,
        rpc: rpc,
        window: const Size(390, 844),
        location: '/documents/new/trade.sales_invoice',
      );
      await _openByKey(app);
      expect(app.shell.docks.shownDock, 'test_panel');
      await app.screen.first(PageBackKeysHarness.kind).systemBack();
      expect(app.shell.docks.shownDock, isNull);
      expect(app.documentForm.exists, isTrue);
      expect(app.location, '/documents/new/trade.sales_invoice');
      // The next «назад» is the page's again.
      await app.screen.first(PageBackKeysHarness.kind).systemBack();
      expect(app.location, isNot('/documents/new/trade.sales_invoice'));
    });

    testWidgets('a panel kept open does not cover the window at the start; '
        'its key shows it', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(390, 844),
        store: {
          'session.period': '2026-03',
          _stored: jsonEncode({'f': 0.3, 'c': false}),
        },
      );
      final docks = app.shell.docks;
      expect(docks.openDock, 'test_panel');
      expect(docks.shownDock, isNull);
      expect(docks.panel('test_panel').exists, isFalse);
      await _openByKey(app);
      expect(app.shell.docks.shownDock, 'test_panel');
    });
  });

  group('the keyboard between the page and the panel', () {
    Future<TestApp> form(WidgetTester tester) {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      return _pump(
        tester,
        rpc: rpc,
        location: '/documents/new/trade.sales_invoice',
      );
    }

    testWidgets('typed right after the key of the closed panel: all of it '
        'in the field of the panel, none in the field of the form', (
      tester,
    ) async {
      // As on the web: a field of the form types the character of a key
      // itself when the browser has not (keepTypedKey).
      refKeepsTypedKeys = true;
      addTearDown(() => refKeepsTypedKeys = false);
      final app = await form(tester);
      await app.documentForm.comment.focus();
      await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, '12345');
      expect(testPanelText.text, '12345');
      expect(app.documentForm.comment.text, '');
      expect(app.shell.docks.panelHasFocus, isTrue);
    });

    testWidgets('the panel open, the focus in the form: the key and what is '
        'typed right after it go to the panel too', (tester) async {
      refKeepsTypedKeys = true;
      addTearDown(() => refKeepsTypedKeys = false);
      final app = await form(tester);
      await _openByKey(app);
      await app.documentForm.comment.focus();
      expect(app.shell.docks.panelHasFocus, isFalse);
      await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, '678');
      expect(testPanelText.text, '678');
      expect(app.documentForm.comment.text, '');
      expect(app.shell.docks.shownDock, 'test_panel');
    });

    testWidgets(
      'Esc gives the field of the form back its caret: «12», the '
      'panel, Esc, «3» — «123»',
      variant: _desktop,
      (tester) async {
        final app = await form(tester);
        final comment = app.documentForm.comment;
        await comment.focus();
        await app.shell.keys.typeAtCaret('12');
        await _openByKey(app);
        expect(app.shell.docks.panelHasFocus, isTrue);
        await app.shell.keys.escape();
        expect(comment.hasFocus, isTrue);
        await app.shell.keys.typeAtCaret('3');
        expect(comment.text, '123');
      },
    );

    testWidgets('the panel opened by the button of the top bar: Esc gives '
        'the focus back to the field of the form, not to the button', (
      tester,
    ) async {
      final app = await form(tester);
      await app.documentForm.comment.focus();
      await app.shell.topBarAction('test_panel').tap();
      expect(app.shell.docks.panelHasFocus, isTrue);
      await app.shell.keys.escape();
      expect(app.documentForm.comment.hasFocus, isTrue);
    });
  });

  group('«назад» of a browser', () {
    late _FakeHistory history;
    late BackHistory platform;
    setUp(() {
      platform = BackHistory.current;
      history = _FakeHistory();
      BackHistory.current = history;
    });
    tearDown(() => BackHistory.current = platform);

    testWidgets('the panel over the form has an entry of its own: «назад» '
        'closes the panel, the form stays; a panel closed by Esc takes its '
        'entry back', (tester) async {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      final app = await _pump(
        tester,
        rpc: rpc,
        window: const Size(390, 844),
        location: '/documents/new/trade.sales_invoice',
      );
      await _openByKey(app);
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(history.pushed, hasLength(1));
      expect(
        history.pushed.single.uri.toString(),
        '/documents/new/trade.sales_invoice',
      );
      // The browser goes back to the entry under it: the same page.
      await app.shell.docks.browserBack(history.pushed.single);
      expect(app.shell.docks.shownDock, isNull);
      expect(app.documentForm.exists, isTrue);
      expect(app.location, '/documents/new/trade.sales_invoice');
      expect(history.backs, 0);
      // Opened again and closed with Esc: the panel takes its entry back.
      await _openByKey(app);
      expect(history.pushed, hasLength(2));
      await app.shell.docks.panel('test_panel').focus();
      await app.shell.keys.escape();
      expect(app.shell.docks.shownDock, isNull);
      expect(history.backs, 1);
      // The browser's notification of that «назад» closes nothing else.
      await app.shell.docks.browserBack(history.pushed.last);
      expect(app.documentForm.exists, isTrue);
      expect(app.location, '/documents/new/trade.sales_invoice');
    });

    testWidgets('beside the page the panel adds no entry', (tester) async {
      final app = await _pump(tester);
      await _openByKey(app);
      expect(app.shell.docks.isOverlay, isFalse);
      expect(history.pushed, isEmpty);
    });
  });

  group('the widest panel beside the page at 1280×700', () {
    for (final (name, location) in const [
      ('a new invoice', '/documents/new/trade.sales_invoice'),
      ('the journal', '/documents?type=trade.sales_invoice'),
      ('a report', '/reports/trial_balance'),
    ]) {
      testWidgets('$name: the page keeps 840 px of the window, nothing '
          'overflows', (tester) async {
        final rpc = _rpc()
          ..onValue('doc.new', invoiceJson(id: null))
          ..onValue('report.run', trialBalanceResult);
        final app = await _pump(
          tester,
          rpc: rpc,
          window: const Size(1280, 700),
          location: location,
        );
        await _openByKey(app);
        await app.shell.docks.widerQuickly(6);
        await app.shell.docks.waitForSave();
        final panel = app.shell.docks.panel('test_panel').rect;
        expect(panel.width, 1280 - 840 - ShellDockArea.handleWidth);
        expect(app.shell.topBar.rect.right, panel.left - 6);
      });
    }

    testWidgets('a window with less room than 840 px beside the narrowest '
        'panel: over the page', (tester) async {
      final app = await _pump(tester, window: const Size(1100, 800));
      await _openByKey(app);
      expect(app.shell.docks.isOverlay, isTrue);
    });
  });

  group('actions of the top bar', () {
    testWidgets('an action of its own: the button, its key, an item of «⋮» '
        'on a phone', (tester) async {
      var runs = 0;
      final action = TopBarAction(
        id: 'test_action',
        icon: DsIcons.bolt,
        tooltip: 'Тестова дія',
        activator: const SingleActivator(
          LogicalKeyboardKey.f12,
          control: true,
          shift: true,
        ),
        onPressed: (_) => runs++,
      );
      final app = await _pump(tester, extra: [shellTopBarAction.add(action)]);
      expect(app.shell.topBarActionKeys, [
        'top-bar-test_panel',
        'top-bar-test_action',
      ]);
      final button = app.shell.topBarAction('test_action');
      expect(button.tooltip, 'Тестова дія (Ctrl+Shift+F12)');
      await button.tap();
      expect(runs, 1);
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      expect(runs, 2);
    });

    testWidgets('an action may open a dock through its context', (
      tester,
    ) async {
      final action = TopBarAction(
        id: 'test_action',
        icon: DsIcons.bolt,
        tooltip: 'Тестова дія',
        onPressed: (ctx) => ctx.toggleDock('test_panel'),
      );
      final app = await _pump(tester, extra: [shellTopBarAction.add(action)]);
      await app.shell.topBarAction('test_action').tap();
      expect(app.shell.docks.shownDock, 'test_panel');
    });
  });

  testWidgets('the modules of the program add one dock to the shell, the '
      'helper, and its button', (tester) async {
    final shell = ShellContributions.of(ActiveModules(clientModules));
    expect([for (final d in shell.docks) d.id], ['helper']);
    expect([for (final a in shell.actions) a.dock?.id], ['helper']);
  });
}

/// The desktop the client runs on: a text field selects all its text when it
/// gets the focus (as in a browser).
final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

/// A browser of a test: what the panel pushed and how many times it went
/// back.
class _FakeHistory extends BackHistory {
  final pushed = <RouteInformation>[];
  int backs = 0;

  @override
  bool get browser => true;

  @override
  void push(RouteInformation entry) => pushed.add(entry);

  @override
  void back() => backs++;
}
