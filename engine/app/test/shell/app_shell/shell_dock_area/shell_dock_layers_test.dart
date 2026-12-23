// The panel of a module and the other layers of the window. A browser «назад»
// over the panel closes only the panel, and the unsaved form under it asks
// nothing. A dialog over the panel closes first and the panel stays. A field
// that hides what is typed keeps the keyboard: the panel key does nothing
// there, so no secret reaches the visible panel. The panel over the page is one
// «назад» layer (`BackLayers`) among the others, without its own browser entry:
// the closing order follows the opening order (the «☰» drawer, a dialog, the
// panel, a layer of its content), and no «назад» is left doing nothing.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/actions/page_back_keys/page_back_keys.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/app_shell/shell_dock_area/shell_dock_area.dart';
import 'package:oblik/shell/app_shell/shell_slots.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/browser_history.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';
import '../../../features/settings/settings_fixtures.dart';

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

_FakeHistory _browser() {
  // Read before it is replaced (a top-level `final` is read lazily; at the
  // teardown it would read the fake itself).
  final platform = BackHistory.current;
  final history = _FakeHistory();
  BackHistory.current = history;
  addTearDown(() => BackHistory.current = platform);
  return history;
}

Future<void> _panelKey(TestApp app) =>
    app.shell.keys.ctrlShift(LogicalKeyboardKey.keyL);

const _phone = Size(390, 844);
const _journal = '/documents?type=trade.sales_invoice';

/// A catalog card (Ctrl+Shift+F11): a phone page with its own «назад» layer.
final _cardAction = TopBarAction(
  id: 'test_card',
  icon: Icons.badge_outlined,
  tooltip: 'Відкрити картку',
  activator: const SingleActivator(
    LogicalKeyboardKey.f11,
    control: true,
    shift: true,
  ),
  onPressed: (ctx) => showAppCard<void>(
    ctx.context,
    builder: (card) => AppCard(
      key: const Key('test-card'),
      title: 'Тестова картка',
      onClose: () => Navigator.of(card).pop(),
      child: const Text('Поля картки'),
    ),
  ),
);

/// The journal of sales invoices with «Тестова панель» in [window], with a
/// browser history.
Future<(TestApp, BrowserHistory)> _phoneJournal(
  WidgetTester tester, {
  Size window = _phone,
}) async {
  addTearDown(BackLayers.reset);
  final history = browserHistory(tester);
  final app = await pumpApp(
    tester,
    standardRpc()..onValue('ui.prefs.set', {'values': <String, Object?>{}}),
    window: window,
    location: _journal,
    modules: withTestPanel(
      extra: [
        shellTopBarAction.add(_cardAction),
        shellDock.add(_forgetfulPanel),
      ],
    ),
  );
  return (app, history);
}

/// A dock whose content lays a «назад» layer over itself («Відкрити свій шар»,
/// `forgetful-open`) and never closes it: not on «назад» ([DockLayer] does that
/// itself) and not when the content is disposed, like a module that forgot
/// `dispose`. Ctrl+Shift+F10.
final _forgetfulPanel = ShellDock(
  id: 'forgetful_panel',
  label: 'Забудькувата панель',
  activator: const SingleActivator(
    LogicalKeyboardKey.f10,
    control: true,
    shift: true,
  ),
  build: (_) => const _ForgetfulBody(),
);

class _ForgetfulBody extends StatefulWidget {
  const _ForgetfulBody();

  @override
  State<_ForgetfulBody> createState() => _ForgetfulBodyState();
}

class _ForgetfulBodyState extends State<_ForgetfulBody> {
  var _layered = false;

  @override
  Widget build(BuildContext context) => TextButton(
    key: const Key('forgetful-open'),
    onPressed: () {
      ShellDockArea.openLayer(
        context,
        onBack: () => setState(() => _layered = false),
      );
      setState(() => _layered = true);
    },
    child: Text(_layered ? 'Свій шар відкрито' : 'Відкрити свій шар'),
  );
}

Future<void> _forgetfulKey(TestApp app) =>
    app.shell.keys.ctrlShift(LogicalKeyboardKey.f10);

Future<void> _openForgetful(TestApp app) =>
    app.screen.byKey(ButtonHarness.kind, const Key('forgetful-open')).tap();

/// The content layer of «Тестова панель» (`test-panel-inner`).
WidgetHarness _inner(TestApp app) =>
    app.screen.byKey(WidgetHarness.kind, const Key('test-panel-inner'));

Future<void> _openInner(TestApp app) => app.screen
    .byKey(ButtonHarness.kind, const Key('test-panel-inner-open'))
    .tap();

WidgetHarness _card(TestApp app) =>
    app.screen.byKey(WidgetHarness.kind, const Key('test-card'));

JsonMap _tokens() {
  JsonMap info() => {
    'source': 'BUILT_IN',
    'configured': false,
    'builtIn': true,
  };
  return {
    'issues': info(),
    'files': info(),
    'repo': 'test-owner/reports',
    'filesRepo': 'test-owner/report-files',
    'webUrl': 'https://github.com',
    'canChange': true,
  };
}

void main() {
  setUp(testPanelText.clear);

  testWidgets('Д3: «назад» of the browser over the panel above an unsaved '
      'form closes the panel; the form asks nothing and keeps what is '
      'typed', (tester) async {
    final history = _browser();
    // The tests start as the program does (`clientApp`): a pushed page has its
    // own address in the browser, while the configuration keeps that of the
    // page under it.
    final shown = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.navigation,
      (call) async {
        if (call.method == 'routeInformationUpdated') {
          shown.add('${(call.arguments as Map)['uri']}');
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.navigation,
        null,
      ),
    );
    final rpc = standardRpc()
      ..onValue('doc.new', invoiceJson(id: null))
      ..onValue('ui.prefs.set', {'values': <String, Object?>{}});
    final app = await pumpApp(
      tester,
      rpc,
      window: const Size(760, 700),
      location: '/documents?type=trade.sales_invoice',
      modules: withTestPanel(),
    );
    // «Створити» of the journal: the form is pushed over it.
    unawaited(app.router.push('/documents/new/trade.sales_invoice'));
    await app.screen.settle();
    expect(shown.last, '/documents/new/trade.sales_invoice');
    final form = app.documentForm;
    await form.comment.focus();
    await form.comment.typeText('набране');
    await _panelKey(app);
    expect(app.shell.docks.isOverlay, isTrue);
    expect(history.pushed, hasLength(1));
    await app.shell.docks.browserBack(history.pushed.single);
    expect(app.shell.docks.shownDock, isNull);
    expect(form.leaveDialog.exists, isFalse);
    expect(app.documentForm.comment.text, 'набране');
    expect(app.location, '/documents/new/trade.sales_invoice');
  });

  testWidgets('Д4: a dialog over the panel (Ctrl+K): «назад» closes the '
      'dialog, the panel stays and has its entry again', (tester) async {
    final history = _browser();
    final rpc = standardRpc()
      ..onValue('doc.new', invoiceJson(id: null))
      ..onValue('ui.prefs.set', {'values': <String, Object?>{}});
    final app = await pumpApp(
      tester,
      rpc,
      window: const Size(760, 700),
      location: '/documents/new/trade.sales_invoice',
      modules: withTestPanel(),
    );
    await _panelKey(app);
    expect(history.pushed, hasLength(1));
    await app.shell.openPalette();
    expect(app.screen.has(CommandPaletteDialogHarness.kind), isTrue);
    expect(app.shell.docks.shownDock, 'test_panel');
    await app.shell.docks.browserBack(history.pushed.single);
    expect(app.screen.has(CommandPaletteDialogHarness.kind), isFalse);
    expect(app.shell.docks.shownDock, 'test_panel');
    expect(history.pushed, hasLength(2));
    expect(history.backs, 0);
    // The next «назад» closes the panel itself.
    await app.shell.docks.browserBack(history.pushed.last);
    expect(app.shell.docks.shownDock, isNull);
    expect(app.documentForm.exists, isTrue);
  });

  group('the panel of a phone is a layer of «назад»', () {
    testWidgets('«назад» closes the panel; its entry was the one of the '
        'layers, none is left', (tester) async {
      final (app, history) = await _phoneJournal(tester);
      expect(history.paths, ['/documents']);
      await _panelKey(app);
      expect(app.shell.docks.isOverlay, isTrue);
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(history.paths, ['/documents', '/documents']);

      await history.personBack();
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
      expect(app.location, _journal);
      // «Вперед» does not reopen what was closed: the same page.
      await history.personForward();
      expect(app.shell.docks.shownDock, isNull);
      expect(app.location, _journal);
    });

    testWidgets('closed another way (Esc) the panel takes the entry back', (
      tester,
    ) async {
      final (app, history) = await _phoneJournal(tester);
      await _panelKey(app);
      await app.shell.keys.escape();
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
      expect(app.location, _journal);
    });

    testWidgets('a dialog over the panel (Ctrl+K): «назад» closes the '
        'dialog, the panel stays; the next «назад» closes the panel — no '
        '«назад» without a deed', (tester) async {
      final (app, history) = await _phoneJournal(tester);
      await _panelKey(app);
      await app.shell.openPalette();
      expect(app.screen.has(CommandPaletteDialogHarness.kind), isTrue);
      expect(history.paths, ['/documents', '/documents']);

      await history.personBack();
      expect(app.screen.has(CommandPaletteDialogHarness.kind), isFalse);
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(history.paths, ['/documents', '/documents']);

      await history.personBack();
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
      expect(app.location, _journal);
    });

    testWidgets('a layer of the content of the panel closes before the '
        'panel', (tester) async {
      final (app, history) = await _phoneJournal(tester);
      await _panelKey(app);
      await _openInner(app);
      expect(_inner(app).exists, isTrue);
      expect(history.paths, ['/documents', '/documents']);

      await history.personBack();
      expect(_inner(app).exists, isFalse);
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(history.paths, ['/documents', '/documents']);

      await history.personBack();
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
    });

    testWidgets('a layer of the content goes with the panel: closed by its '
        'key, the panel leaves no entry and no layer', (tester) async {
      final (app, history) = await _phoneJournal(tester);
      await _panelKey(app);
      await _openInner(app);
      await _panelKey(app);
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
      expect(BackLayers.any, isFalse);
    });

    testWidgets('a dialog over a layer of the content, over the panel: one '
        '«назад» each, in the order back', (tester) async {
      final (app, history) = await _phoneJournal(tester);
      await _panelKey(app);
      await _openInner(app);
      await app.shell.openPalette();
      expect(history.paths, ['/documents', '/documents']);

      await history.personBack();
      expect(app.screen.has(CommandPaletteDialogHarness.kind), isFalse);
      expect(_inner(app).exists, isTrue);
      await history.personBack();
      expect(_inner(app).exists, isFalse);
      expect(app.shell.docks.shownDock, 'test_panel');
      await history.personBack();
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
    });

    for (final (width, window) in [
      ('a phone', _phone),
      // A dialog is a layer at any width, so is the panel over it.
      ('1440×900', const Size(1440, 900)),
    ]) {
      testWidgets('$width: the panel over a card (L5c): «назад» closes the '
          'panel, the card stays; the next one closes the card', (
        tester,
      ) async {
        final (app, history) = await _phoneJournal(tester, window: window);
        await app.shell.keys.ctrlShift(LogicalKeyboardKey.f11);
        expect(_card(app).exists, isTrue);
        await _panelKey(app);
        expect(app.shell.docks.isOverDialog, isTrue);
        expect(history.paths, ['/documents', '/documents']);
        // A content layer of the panel over the card closes first.
        await _openInner(app);
        await history.personBack();
        expect(_inner(app).exists, isFalse);
        expect(app.shell.docks.isOverDialog, isTrue);

        await history.personBack();
        expect(app.shell.docks.isOverDialog, isFalse);
        expect(_card(app).exists, isTrue);
        expect(history.paths, ['/documents', '/documents']);

        await history.personBack();
        expect(_card(app).exists, isFalse);
        expect(history.paths, ['/documents']);
        expect(app.location, _journal);
      });
    }

    // «⋮» over the panel stayed open, «назад» closed the panel under it.
    testWidgets('«⋮» over the panel: «назад» closes the menu, the panel '
        'stays; the next one closes the panel', (tester) async {
      final (app, history) = await _phoneJournal(tester);
      await _panelKey(app);
      expect(history.paths, ['/documents', '/documents']);
      await app.screen.button(const Key('test-panel-menu')).tap();
      final menu = MenuHarness(tester);
      expect(menu.labels, ['Пункт панелі']);
      expect(history.paths, ['/documents', '/documents']);

      await history.personBack();
      expect(menu.isOpen, isFalse);
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(history.paths, ['/documents', '/documents']);

      await history.personBack();
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
      expect(app.location, _journal);
    });

    testWidgets('the key of the panel from the drawer «☰»: the panel takes '
        'the place of the drawer, one «назад» closes it and the page is as '
        'it was', (tester) async {
      final (app, history) = await _phoneJournal(tester);
      await app.shell.openNavMenu();
      expect(history.paths, ['/documents', '/documents']);
      await _panelKey(app);
      expect(app.shell.drawer.isOpen, isFalse);
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(history.paths, ['/documents', '/documents']);

      await history.personBack();
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
      expect(app.location, _journal);
    });

    testWidgets('a link that goes to another page closes the panel and the '
        'layer of its content; the new page takes the place of their entry', (
      tester,
    ) async {
      final (app, history) = await _phoneJournal(tester);
      await _panelKey(app);
      await _openInner(app);
      app.router.go(AppRoutes.dashboard);
      await app.screen.settle();
      expect(app.shell.docks.shownDock, isNull);
      expect(BackLayers.any, isFalse);
      expect(history.paths, ['/documents', AppRoutes.dashboard]);
      await history.personBack();
      expect(app.location, _journal);
    });

    testWidgets('beside the page (1440×900) the panel and the layer of its '
        'content add no entry; «назад» is the page\'s', (tester) async {
      final (app, history) = await _phoneJournal(
        tester,
        window: const Size(1440, 900),
      );
      await _panelKey(app);
      expect(app.shell.docks.isOverlay, isFalse);
      await _openInner(app);
      expect(history.pushes, 0);
      expect(BackLayers.any, isFalse);
      // The window narrows: the panel goes over the page as a layer that holds
      // its content's layer; wider again, the panel is beside the page and its
      // entry is taken back.
      tester.view.physicalSize = const Size(1000, 900);
      await app.screen.settle();
      expect(app.shell.docks.isOverlay, isTrue);
      expect(history.paths, ['/documents', '/documents']);
      await history.personBack();
      expect(_inner(app).exists, isFalse);
      expect(app.shell.docks.shownDock, 'test_panel');
      tester.view.physicalSize = const Size(1440, 900);
      await app.screen.settle();
      await tester.pump(const Duration(milliseconds: 700));
      await app.screen.settle();
      expect(app.shell.docks.isOverlay, isFalse);
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(history.paths, ['/documents']);
    });

    testWidgets('the window widens and narrows with a layer of the content '
        'open: it stays on the screen, beside the page it adds no entry, '
        'over the page again it closes before the panel', (tester) async {
      final (app, history) = await _phoneJournal(
        tester,
        window: const Size(1000, 900),
      );
      await _panelKey(app);
      expect(app.shell.docks.isOverlay, isTrue);
      await _openInner(app);
      expect(history.paths, ['/documents', '/documents']);
      tester.view.physicalSize = const Size(1440, 900);
      await app.screen.settle();
      await tester.pump(const Duration(milliseconds: 700));
      await app.screen.settle();
      expect(app.shell.docks.isOverlay, isFalse);
      expect(_inner(app).exists, isTrue);
      expect(BackLayers.any, isFalse);
      expect(history.paths, ['/documents']);

      tester.view.physicalSize = const Size(1000, 900);
      await app.screen.settle();
      expect(app.shell.docks.isOverlay, isTrue);
      expect(history.paths, ['/documents', '/documents']);
      await history.personBack();
      expect(_inner(app).exists, isFalse);
      expect(app.shell.docks.shownDock, 'test_panel');
      await history.personBack();
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
      expect(app.location, _journal);
    });

    // One rule at every width: a dialog is a layer on a desktop too, and the
    // panel beside the page is not one.
    testWidgets('1440×900: a dialog is a layer — one entry, «назад» closes '
        'it, Esc takes the entry back; the panel beside the page adds none', (
      tester,
    ) async {
      final (app, history) = await _phoneJournal(
        tester,
        window: const Size(1440, 900),
      );
      await app.shell.openPalette();
      expect(app.screen.has(CommandPaletteDialogHarness.kind), isTrue);
      expect(history.paths, ['/documents', '/documents']);
      await app.shell.keys.escape();
      expect(history.paths, ['/documents']);

      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f11);
      expect(_card(app).exists, isTrue);
      expect(history.paths, ['/documents', '/documents']);
      await history.personBack();
      expect(_card(app).exists, isFalse);
      expect(history.paths, ['/documents']);
      expect(app.location, _journal);

      // Beside the page the panel is part of the layout, not a layer; a
      // dialog opened with it is.
      await _panelKey(app);
      expect(app.shell.docks.isOverlay, isFalse);
      expect(history.paths, ['/documents']);
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f11);
      expect(history.paths, ['/documents', '/documents']);
      await history.personBack();
      expect(_card(app).exists, isFalse);
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(history.paths, ['/documents']);
      expect(BackLayers.any, isFalse);
    });

    testWidgets('a content gone without closing its layer (another dock '
        'took the panel) leaves no «назад» without a deed', (tester) async {
      final (app, history) = await _phoneJournal(tester);
      await _forgetfulKey(app);
      await _openForgetful(app);
      expect(history.paths, ['/documents', '/documents']);
      await _panelKey(app);
      expect(app.shell.docks.shownDock, 'test_panel');

      await history.personBack();
      expect(tester.takeException(), isNull);
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
      expect(BackLayers.any, isFalse);
    });

    testWidgets('a content gone with the panel without closing its layer: '
        'the panel opened again does not take it back', (tester) async {
      final (app, history) = await _phoneJournal(tester);
      await _forgetfulKey(app);
      await _openForgetful(app);
      await _forgetfulKey(app);
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);

      await _panelKey(app);
      expect(history.paths, ['/documents', '/documents']);
      await history.personBack();
      expect(tester.takeException(), isNull);
      expect(app.shell.docks.shownDock, isNull);
      expect(history.paths, ['/documents']);
    });
  });

  group('Н13: a field that hides what is typed keeps the keyboard', () {
    Future<TestApp> tokens(WidgetTester tester, {bool open = false}) async {
      final rpc = settingsRpc()
        ..on('bug.token.get', (_) => _tokens())
        ..onValue('ui.prefs.set', {'values': <String, Object?>{}});
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.bugReportSettings,
        modules: withTestPanel(),
      );
      if (open) await _panelKey(app);
      return app;
    }

    testWidgets('the token of «Налаштування»: the key of the panel does '
        'nothing, what is typed after it stays in the field', (tester) async {
      final app = await tokens(tester);
      final token = app.screen.field('issuesToken');
      await token.focus();
      await app.shell.keys.typeAtCaret('ghp_secret');
      await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, 'xyz');
      expect(app.shell.docks.shownDock, isNull);
      expect(token.hasFocus, isTrue);
      expect(testPanelText.text, isEmpty);
      expect(app.shell.docks.panel('test_panel').exists, isFalse);
    });

    testWidgets('the panel open beside: the key from the token field does '
        'not take the keyboard into the panel', (tester) async {
      final app = await tokens(tester, open: true);
      final token = app.screen.field('issuesToken');
      await token.focus();
      await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, 'xyz');
      expect(app.shell.docks.shownDock, 'test_panel');
      expect(app.shell.docks.panelHasFocus, isFalse);
      expect(token.hasFocus, isTrue);
      expect(testPanelText.text, isEmpty);
    });

    testWidgets('the password of the login: the shell is not there, the key '
        'of the panel does nothing', (tester) async {
      final app = await pumpApp(
        tester,
        withAuth(standardRpc()),
        modules: withTestPanel(),
      );
      final login = app.login;
      await login.keys.arrowDown();
      await login.password.focus();
      await login.password.enterText('secret1');
      await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
      expect(app.screen.has(ShellDockAreaHarness.kind), isFalse);
      expect(login.password.hasFocus, isTrue);
      expect(login.password.text, 'secret1');
    });
  });
}
