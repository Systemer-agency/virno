// The button of a dock is always at hand: on a phone, a tablet and a desktop it
// is on the top bar, never an item of «⋮» or «☰». It stays when the page
// scrolls, with the on-screen keyboard, in a form, a report and a dialog that
// fills the window, and it covers no field, amount or button (the button must
// always be visible). The module supplies its face (`ShellMark`); the shell
// controls the size, the position, the tooltip and the key. Over a dialog the
// panel is a separate dialog. The module is «Тестова панель»
// (test/support/test_panel_module.dart).
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/slot.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/bases/bases_api.dart';
import 'package:oblik/features/bases/demo_fill.dart';
import 'package:oblik/shell/app_shell/shell_dock_area/shell_dock_area.dart'
    show TextEdit, afterLeaving;
import 'package:oblik/shell/app_shell/shell_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';
import '../../../support/test_theme.dart';

const _phone = Size(390, 844);
const _tablet = Size(820, 1180);
const _sizes = [_phone, _tablet, Size(1280, 700), Size(2560, 1440)];

String _name(Size s) => '${s.width.toInt()}×${s.height.toInt()}';

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
  ..onValue('doc.new', invoiceJson(id: null))
  // Filling the demo database never ends, so its strip stays over the bar.
  ..on('infobase.demo.extend', (_) => Completer<Object?>().future);

/// A long-running fill of a demo database: its strip sits above the top bar and
/// pushes the bar down.
void _bannerOver(TestApp app) => unawaited(
  app.container
      .read(demoFillProvider.notifier)
      .run(
        app.container.read(basesApiProvider),
        id: 'nova-baza-5e6f',
        name: 'Повна демо',
        first: BaseSeeding.fromJson({
          'volume': 'FULL',
          'from': '2025-01',
          'through': '2025-03-31',
          'cursor': '2024-12-31',
          'complete': false,
          'months': 3,
          'monthsDone': 0,
        }),
      ),
);

/// A catalog card over the page (a phone page): [_title].
final _cardAction = TopBarAction(
  id: 'test_card',
  icon: DsIcons.badge,
  tooltip: 'Відкрити картку',
  activator: const SingleActivator(
    LogicalKeyboardKey.f11,
    control: true,
    shift: true,
  ),
  onPressed: (ctx) => showAppCard<void>(
    ctx.context,
    builder: (card) => AppCard(
      title: _title,
      onClose: () => Navigator.of(card).pop(),
      child: const Text('Поля картки'),
    ),
  ),
);

/// A full-size window (on a desktop: the mark editor, a report's print view)
/// with its «Закрити».
final _fullAction = TopBarAction(
  id: 'test_full',
  icon: DsIcons.open,
  tooltip: 'Відкрити повне вікно',
  activator: const SingleActivator(
    LogicalKeyboardKey.f10,
    control: true,
    shift: true,
  ),
  onPressed: (ctx) => showAppDialog<void>(
    ctx.context,
    builder: (_) => const AppDialog(
      title: 'Повне вікно',
      size: DialogSize.full,
      closeButton: true,
      child: Text('Вміст повного вікна'),
    ),
  ),
);

/// A dialog of a module that fills the window of a phone (a page): a long
/// title, as a card of a catalog opened from a field has.
const _title =
    'Довга назва вікна, що доходить до правого краю верхньої смуги телефона';

/// The field of the dialog [_title], focused when the dialog opens.
final _dialogText = TextEditingController();

/// A separate action (Ctrl+Shift+F12) that opens [_title].
final _dialogAction = TopBarAction(
  id: 'test_dialog',
  icon: DsIcons.open,
  tooltip: 'Відкрити вікно',
  activator: const SingleActivator(
    LogicalKeyboardKey.f12,
    control: true,
    shift: true,
  ),
  onPressed: (ctx) => showAppDialog<void>(
    ctx.context,
    builder: (_) => AppDialog(
      title: _title,
      size: DialogSize.medium,
      child: TextField(
        key: const Key('test-dialog-field'),
        controller: _dialogText,
        autofocus: true,
      ),
    ),
  ),
);

Future<TestApp> _pump(
  WidgetTester tester, {
  Size window = _phone,
  String location = '/',
  List<Contribution> extra = const [],
}) => pumpApp(
  tester,
  _rpc(),
  location: location,
  window: window,
  modules: withTestPanel(extra: extra),
);

void main() {
  setUp(() {
    testPanelText.clear();
    _dialogText.clear();
  });

  group('on the bar at every size', () {
    for (final size in _sizes) {
      testWidgets('${_name(size)}: the button with the face of the module, '
          'within the bar; a tap and the key open the panel', (tester) async {
        final app = await _pump(tester, window: size);
        final button = app.shell.topBarAction('test_panel');
        expect(button.exists, isTrue);
        expect(button.tooltip, 'Тестова панель (Ctrl+Shift+L)');
        expect(
          app.shell.topBarMark('test_panel').rect.size,
          const Size.square(ShellMark.buttonSize),
        );
        // It stays within the bar and the window and covers nothing of the
        // page.
        final bar = app.shell.topBar.rect;
        expect(bar.contains(button.rect.topLeft), isTrue);
        expect(
          bar.contains(button.rect.bottomRight - const Offset(1, 1)),
          isTrue,
        );
        expect(button.rect.right, lessThanOrEqualTo(size.width));
        await button.tap();
        expect(app.shell.docks.shownDock, 'test_panel');
        expect(app.shell.docks.headerMark('test_panel').exists, isTrue);
        await app.shell.docks.closeButton('test_panel').tap();
        expect(app.shell.docks.shownDock, isNull);
        await app.shell.keys.ctrlShift(LogicalKeyboardKey.keyL);
        expect(app.shell.docks.shownDock, 'test_panel');
      });
    }

    testWidgets('a phone: not an item of «⋮»; an action of its own is', (
      tester,
    ) async {
      final app = await _pump(
        tester,
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      expect(app.shell.topBarActionKeys, ['top-bar-test_panel']);
      final menu = await app.shell.openAppMenu();
      expect(menu.labels.where((l) => l.contains('Тестова панель')), isEmpty);
      expect(
        menu.labels.where((l) => l.contains('Відкрити вікно')),
        hasLength(1),
      );
    });

    testWidgets('a dock without a mark: its icon on the bar', (tester) async {
      final plain = ShellDock(
        id: 'plain_panel',
        label: 'Проста панель',
        activator: const SingleActivator(
          LogicalKeyboardKey.digit9,
          control: true,
          shift: true,
        ),
        build: (_) => const Text('Вміст простої панелі'),
      );
      final app = await _pump(
        tester,
        extra: [
          shellDock.add(plain),
          shellTopBarAction.add(
            TopBarAction.openDock(plain, icon: DsIcons.module),
          ),
        ],
      );
      expect(app.shell.topBarActionKeys, [
        'top-bar-test_panel',
        'top-bar-plain_panel',
      ]);
      expect(app.shell.topBarMark('plain_panel').exists, isFalse);
      await app.shell.topBarAction('plain_panel').tap();
      expect(app.shell.docks.shownDock, 'plain_panel');
      expect(app.shell.docks.headerMark('plain_panel').exists, isFalse);
    });
  });

  group('in every state of the page', () {
    for (final size in [_phone, _tablet]) {
      testWidgets('${_name(size)}: not in a scroll view of the page — a '
          'journal, a form and a report keep it', (tester) async {
        for (final location in [
          '/documents?type=trade.sales_invoice',
          '/documents/new/trade.sales_invoice',
          '/reports/trial_balance',
        ]) {
          final app = await _pump(tester, window: size, location: location);
          expect(app.location, location);
          expect(app.shell.topBarAction('test_panel').exists, isTrue);
          expect(app.shell.topBarActionScrolls('test_panel'), isFalse);
        }
      });

      testWidgets('${_name(size)}: the keyboard of the screen is up in a '
          'form — the button is above it and opens the panel', (tester) async {
        final app = await _pump(
          tester,
          window: size,
          location: '/documents/new/trade.sales_invoice',
        );
        tester.view.viewInsets = const FakeViewPadding(bottom: 300);
        addTearDown(tester.view.resetViewInsets);
        await app.screen.settle();
        final button = app.shell.topBarAction('test_panel');
        expect(button.rect.bottom, lessThan(size.height - 300));
        await button.tap();
        expect(app.shell.docks.shownDock, 'test_panel');
      });
    }
  });

  group('over a dialog', () {
    testWidgets('a phone: a dialog fills the window; the button stands on its '
        'place over it, its title keeps out of the strip of the buttons', (
      tester,
    ) async {
      final app = await _pump(
        tester,
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      final place = app.shell.topBarAction('test_panel').rect;
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      final dialog = app.screen.first(AppDialogHarness.kind);
      expect(dialog.isPage, isTrue);
      final over = app.shell.dialogTopBarAction('test_panel');
      expect(over.exists, isTrue);
      expect(over.rect, place);
      expect(over.tooltip, 'Тестова панель (Ctrl+Shift+L)');
      // Neither the title nor «Назад» is hidden under the buttons over the
      // dialog (this one and «Повідомити про проблему»).
      final title = dialog.titleRect(_title);
      expect(title.right, lessThanOrEqualTo(over.rect.left));
      expect(dialog.dismissButton.rect.overlaps(over.rect), isFalse);
    });

    testWidgets('its tap opens the panel over the dialog; «←» closes it and '
        'the dialog is as it was', (tester) async {
      final app = await _pump(
        tester,
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      await app.shell.dialogTopBarAction('test_panel').tap();
      final docks = app.shell.docks;
      expect(docks.isOverDialog, isTrue);
      final panel = docks.overDialogPanel('test_panel');
      expect(panel.rect.width, _phone.width);
      expect(docks.headerMark('test_panel').exists, isTrue);
      // The first field of the panel has the keyboard.
      await app.screen.keys.typeText('питання');
      expect(testPanelText.text, 'питання');
      // No second mark over the panel's own header.
      expect(app.shell.dialogTopBarAction('test_panel').exists, isFalse);
      final close = docks.overDialogClose('test_panel');
      expect(close.tooltip, 'Закрити панель (Ctrl+Shift+L)');
      await close.tap();
      expect(docks.overDialogPanel('test_panel').exists, isFalse);
      expect(app.screen.first(AppDialogHarness.kind).title, _title);
      // The shell panel did not open under the dialog.
      expect(docks.openDock, isNull);
    });

    // The button is outside the dialog: with the focus on it the dialog would
    // take the focus back onto nothing, and one Tab would be lost on every
    // round.
    testWidgets('Tab goes round inside the dialog and never to the button', (
      tester,
    ) async {
      for (final window in [_phone, const Size(1280, 700)]) {
        final app = await _pump(
          tester,
          window: window,
          extra: [shellTopBarAction.add(_dialogAction)],
        );
        await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
        expect(app.shell.dialogTopBarAction('test_panel').exists, isTrue);
        final dialog = app.screen.first(AppDialogHarness.kind);
        for (var i = 0; i < 8; i++) {
          await app.screen.keys.tab();
          expect(
            dialog.hasFocus,
            isTrue,
            reason: 'Tab ${i + 1}: ${app.screen.focusedDescription}',
          );
        }
        await app.screen.keys.escape();
      }
    });

    testWidgets('the key of the dock in a dialog opens the panel over it; '
        'pressed there, closes it; Esc closes it too', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(1280, 700),
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      expect(app.screen.first(AppDialogHarness.kind).isPage, isFalse);
      await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
      final docks = app.shell.docks;
      expect(docks.overDialogPanel('test_panel').exists, isTrue);
      // A panel over the page: as wide as one, at the right edge.
      final panel = docks.overDialogPanel('test_panel').rect;
      expect(panel.width, 420);
      expect(panel.right, 1280);
      await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
      expect(docks.overDialogPanel('test_panel').exists, isFalse);
      expect(app.screen.first(AppDialogHarness.kind).title, _title);
      await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
      expect(docks.overDialogPanel('test_panel').exists, isTrue);
      await app.screen.keys.escape();
      expect(docks.overDialogPanel('test_panel').exists, isFalse);
      expect(app.screen.first(AppDialogHarness.kind).title, _title);
    });

    testWidgets('the palette fills the window of a phone: it starts under '
        'the strip of the buttons, none of them lies on its field', (
      tester,
    ) async {
      final app = await _pump(tester);
      final palette = await app.shell.openPalette();
      final over = app.shell.dialogTopBarAction('test_panel');
      expect(over.exists, isTrue);
      expect(palette.query.rect.overlaps(over.rect), isFalse);
    });

    testWidgets('the panel open beside the page, a dialog of the page over '
        'it: the button over the dialog and the key open the panel over the '
        'dialog', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(1440, 900),
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      await app.shell.topBarAction('test_panel').tap();
      expect(app.shell.docks.shownDock, 'test_panel');
      await app.shell.topBarAction('test_dialog').tap();
      expect(app.screen.first(AppDialogHarness.kind).title, _title);
      final over = app.shell.dialogTopBarAction('test_panel');
      expect(over.exists, isTrue);
      await over.tap();
      final docks = app.shell.docks;
      expect(docks.overDialogPanel('test_panel').exists, isTrue);
      await app.screen.keys.escape();
      expect(docks.overDialogPanel('test_panel').exists, isFalse);
      await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
      expect(docks.overDialogPanel('test_panel').exists, isTrue);
      // The panel beside the page stays as it was.
      expect(docks.shownDock, 'test_panel');
    });

    testWidgets('a question the panel opened itself: no second panel over '
        'it, no button over it', (tester) async {
      final asking = ShellDock(
        id: 'asking_panel',
        label: 'Панель із питанням',
        activator: const SingleActivator(
          LogicalKeyboardKey.digit9,
          control: true,
          shift: true,
        ),
        build: (context) => Builder(
          builder: (context) => TextButton(
            key: const Key('asking-panel-ask'),
            onPressed: () => showAppDialog<void>(
              context,
              builder: (_) => const AppDialog(
                title: 'Питання панелі',
                child: Text('Справді?'),
              ),
            ),
            child: const Text('Запитати'),
          ),
        ),
      );
      final app = await _pump(
        tester,
        window: const Size(1440, 900),
        extra: [
          shellDock.add(asking),
          shellTopBarAction.add(
            TopBarAction.openDock(asking, icon: DsIcons.help),
          ),
        ],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.digit9);
      expect(app.shell.docks.shownDock, 'asking_panel');
      // The keyboard is on «Запитати»: Enter asks.
      await app.screen.keys.enter();
      expect(app.screen.first(AppDialogHarness.kind).title, 'Питання панелі');
      expect(app.shell.dialogTopBarAction('asking_panel').exists, isFalse);
      await app.screen.keys.ctrlShift(LogicalKeyboardKey.digit9);
      expect(app.shell.docks.isOverDialog, isFalse);
      expect(app.shell.docks.overDialogPanel('asking_panel').exists, isFalse);
    });

    testWidgets('typed right after the key in a dialog: all of it in the field '
        'of the panel, nothing in the dialog', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(1280, 700),
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      await app.screen
          .byKey(WidgetHarness.kind, const Key('test-dialog-field'))
          .focus();
      await app.screen.keys.typeText('Склад');
      final docks = app.shell.docks;
      await docks.keyThenType(LogicalKeyboardKey.keyL, 'qwerty');
      expect(docks.overDialogPanel('test_panel').exists, isTrue);
      expect(testPanelText.text, 'qwerty');
      expect(_dialogText.text, 'Склад');
    });

    testWidgets('back from the panel over a dialog: the field of the dialog '
        'has its text and its caret, the next key goes there', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(1280, 700),
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      await app.screen
          .byKey(WidgetHarness.kind, const Key('test-dialog-field'))
          .focus();
      await app.screen.keys.typeText('Склад');
      // The caret after «Ск».
      for (var i = 0; i < 3; i++) {
        await app.screen.keys.press(LogicalKeyboardKey.arrowLeft);
      }
      final docks = app.shell.docks;
      await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
      expect(docks.overDialogPanel('test_panel').exists, isTrue);
      // Closed with its key, then «5» immediately.
      await docks.pressKeyOnly(LogicalKeyboardKey.keyL);
      await app.screen.keys.typeAtCaret('5', settle: false);
      await docks.settle();
      expect(_dialogText.text, 'Ск5лад');
      // Closed by Esc: the same.
      await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
      await app.screen.keys.escape();
      await app.screen.keys.typeAtCaret('7');
      expect(_dialogText.text, 'Ск57лад');
    }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

    testWidgets('typed while the panel over a dialog goes away — at once, at '
        'a third and at two thirds of its way, after its key and after Esc: '
        'every key in the field of the dialog, at its caret', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(1280, 700),
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      await app.screen
          .byKey(WidgetHarness.kind, const Key('test-dialog-field'))
          .focus();
      await app.screen.keys.typeText('Склад');
      // The caret after «Ск».
      for (var i = 0; i < 3; i++) {
        await app.screen.keys.press(LogicalKeyboardKey.arrowLeft);
      }
      final docks = app.shell.docks;
      final third = DsDuration.dockClose.inMilliseconds ~/ 3;
      var digit = 0;
      for (final byEsc in [false, true]) {
        for (final wait in [0, third, 2 * third]) {
          await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
          expect(docks.overDialogPanel('test_panel').exists, isTrue);
          if (byEsc) {
            await docks.pressOnly(LogicalKeyboardKey.escape);
          } else {
            await docks.pressKeyOnly(LogicalKeyboardKey.keyL);
          }
          if (wait > 0) await tester.pump(Duration(milliseconds: wait));
          // A key as the keyboard sends it, not the input method: the field
          // takes it only once its input is back.
          await docks.typeOnly('${++digit}');
          await docks.settle();
          expect(docks.overDialogPanel('test_panel').exists, isFalse);
        }
      }
      expect(_dialogText.text, 'Ск123456лад');
      expect(testPanelText.text, isEmpty);
    }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

    testWidgets('the panel over a dialog rebuilt on its way out (the window '
        'changed, as a browser does when its input moves): its key opens it '
        'again, by Esc and by the key (С5, seen live)', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(1280, 700),
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      final docks = app.shell.docks;
      var width = 1280.0;
      for (final byEsc in [true, false, true]) {
        await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
        expect(docks.overDialogPanel('test_panel').exists, isTrue);
        if (byEsc) {
          await docks.pressOnly(LogicalKeyboardKey.escape);
        } else {
          await docks.pressKeyOnly(LogicalKeyboardKey.keyL);
        }
        await tester.pump();
        // Resizing the window while the panel is leaving rebuilds its route.
        tester.view.physicalSize = Size(width += 2, 700);
        await tester.pump(const Duration(milliseconds: 50));
        await docks.settle();
        expect(docks.overDialogPanel('test_panel').exists, isFalse);
      }
      await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
      expect(docks.overDialogPanel('test_panel').exists, isTrue);
    });

    testWidgets('typed while the panel over a dialog goes away into a field '
        'whose input is back already (an ordinary field in a browser): each '
        'key once, at the caret', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(1280, 700),
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      await app.screen
          .byKey(WidgetHarness.kind, const Key('test-dialog-field'))
          .focus();
      await app.screen.keys.typeText('Склад');
      for (var i = 0; i < 3; i++) {
        await app.screen.keys.press(LogicalKeyboardKey.arrowLeft);
      }
      final docks = app.shell.docks;
      final keys = app.screen.keys;
      for (final byEsc in [false, true]) {
        await keys.ctrlShift(LogicalKeyboardKey.keyL);
        if (byEsc) {
          await docks.pressOnly(LogicalKeyboardKey.escape);
        } else {
          await docks.pressKeyOnly(LogicalKeyboardKey.keyL);
        }
        await tester.pump();
        // «1» as a browser delivers it: the key (kept by the area) and the text
        // from the page's input, which the field takes itself.
        await docks.typeOnly('1');
        await keys.typeAtCaret('1', settle: false);
        // «2» only as a key: the input of the field missed it.
        await docks.typeOnly('2');
        await keys.typeAtCaret('2', settle: false);
        await docks.settle();
      }
      expect(_dialogText.text, 'Ск1212лад');
    }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

    testWidgets('a key typed as the panel over a dialog goes away, and the '
        'panel opened again at once: the key is the dialog\'s, not the new '
        'panel\'s (С5, seen live)', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(1280, 700),
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      await app.screen
          .byKey(WidgetHarness.kind, const Key('test-dialog-field'))
          .focus();
      await app.screen.keys.typeText('Склад');
      final docks = app.shell.docks;
      await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyL);
      await docks.pressKeyOnly(LogicalKeyboardKey.keyL);
      await docks.typeOnly('7');
      await docks.pressKeyOnly(LogicalKeyboardKey.keyL);
      await docks.settle();
      expect(docks.overDialogPanel('test_panel').exists, isTrue);
      expect(testPanelText.text, isEmpty);
      await docks.pressKeyOnly(LogicalKeyboardKey.keyL);
      await docks.settle();
      expect(_dialogText.text, 'Склад7');
    }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

    testWidgets('over a dialog the panel slides in from the right edge, as '
        'from the shell', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(1280, 700),
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      final docks = app.shell.docks;
      await docks.pressKeyOnly(LogicalKeyboardKey.keyL);
      await tester.pump();
      await tester.pump(
        Duration(milliseconds: DsDuration.dockOpen.inMilliseconds ~/ 4),
      );
      final moving = docks.overDialogPanel('test_panel').rect;
      expect(moving.left, greaterThan(1280 - 420));
      expect(moving.left, lessThan(1280));
      expect(moving.width, 420);
      await docks.settle();
      expect(docks.overDialogPanel('test_panel').rect.left, 1280 - 420);
    });

    testWidgets('no dialog: no button over the bar', (tester) async {
      final app = await _pump(tester);
      expect(app.shell.dialogTopBarAction('test_panel').exists, isFalse);
    });
  });

  group('the strip of the buttons over the dialogs', () {
    testWidgets('a phone: the card of a catalog is a page, its path and '
        '«Назад» keep out of the strip', (tester) async {
      final app = await _pump(
        tester,
        extra: [shellTopBarAction.add(_cardAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f11);
      final card = app.screen.first(AppCardHarness.kind);
      expect(card.isPage, isTrue);
      final over = app.shell.dialogTopBarAction('test_panel');
      expect(over.exists, isTrue);
      expect(card.headerRect.right, lessThanOrEqualTo(over.rect.left));
      expect(card.backButton.rect.overlaps(over.rect), isFalse);
    });

    testWidgets('a desktop: a window of the full size keeps its title and '
        '«Закрити» out of the strip', (tester) async {
      final app = await _pump(
        tester,
        window: const Size(1440, 900),
        extra: [shellTopBarAction.add(_fullAction)],
      );
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f10);
      final dialog = app.screen.first(AppDialogHarness.kind);
      final over = app.shell.dialogTopBarAction('test_panel');
      expect(over.exists, isTrue);
      expect(dialog.closeButton.rect.right, lessThanOrEqualTo(over.rect.left));
      expect(
        dialog.titleRect('Повне вікно').right,
        lessThanOrEqualTo(over.rect.left),
      );
    });

    testWidgets('a phone with a banner over the top bar: the buttons are '
        'lower, the page of the dialog starts under them', (tester) async {
      final app = await _pump(
        tester,
        extra: [shellTopBarAction.add(_dialogAction)],
      );
      _bannerOver(app);
      await app.screen.settle();
      final place = app.shell.topBarAction('test_panel').rect;
      expect(place.top, greaterThan(DsPage.titleBarHeight));
      await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
      final dialog = app.screen.first(AppDialogHarness.kind);
      final over = app.shell.dialogTopBarAction('test_panel');
      expect(over.rect, place);
      expect(
        dialog.titleRect(_title).top,
        greaterThanOrEqualTo(over.rect.bottom),
      );
      expect(dialog.dismissButton.rect.overlaps(over.rect), isFalse);
      // The palette too.
      await app.screen.keys.escape();
      final palette = await app.shell.openPalette();
      expect(palette.query.rect.overlaps(over.rect), isFalse);
      expect(palette.query.rect.top, greaterThanOrEqualTo(over.rect.bottom));
    });
  });

  testWidgets('the keyboard on the button with a face: a ring of the focus of '
      'the theme around it', (tester) async {
    final app = await _pump(tester, window: const Size(1440, 900));
    expect(app.shell.topBarFaceRing('test_panel'), isNull);
    await app.shell.topBarAction('test_panel').focus();
    expect(
      app.shell.topBarFaceRing('test_panel'),
      testThemeVariant.spec.colors.focusRing,
    );
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

  group('the field of the dialog after the panel went away (С6, Д6, Д7)', () {
    const kept = TextEditingValue(
      text: 'Склад',
      selection: TextSelection.collapsed(offset: 2),
    );
    TextEditingValue at(String text, int caret) => TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: caret),
    );
    test('it took nothing (the search of Ctrl+K): all of it at the caret', () {
      expect(
        afterLeaving(kept: kept, now: 'Склад', edits: ['1', '2']),
        at('Ск12лад', 4),
      );
    });
    test('it took all (an ordinary field in a browser): nothing more', () {
      expect(
        afterLeaving(kept: kept, now: 'Ск12лад', edits: ['1', '2']),
        at('Ск12лад', 4),
      );
    });
    test('it took the last: the first go in before them', () {
      expect(
        afterLeaving(kept: kept, now: 'Ск3лад', edits: ['1', '2', '3']),
        at('Ск123лад', 5),
      );
    });
    test('Backspace after characters takes the last back, in either field '
        '(Д6)', () {
      expect(
        afterLeaving(
          kept: kept,
          now: 'Ск12лад',
          edits: ['1', '2', TextEdit.backspace],
        ),
        at('Ск1лад', 3),
      );
      expect(
        afterLeaving(
          kept: kept,
          now: 'Склад',
          edits: ['1', '2', TextEdit.backspace],
        ),
        at('Ск1лад', 3),
      );
    });
    test('Backspace with nothing typed takes the character before the caret '
        '(Д6)', () {
      expect(
        afterLeaving(kept: kept, now: 'Склад', edits: [TextEdit.backspace]),
        at('Слад', 1),
      );
    });
    test('the selection is replaced by the first character, or taken by '
        'Backspace (Д7)', () {
      const selected = TextEditingValue(
        text: 'ОСВ1',
        selection: TextSelection(baseOffset: 0, extentOffset: 4),
      );
      expect(
        afterLeaving(kept: selected, now: 'ОСВ1', edits: ['Z']),
        at('Z', 1),
      );
      expect(afterLeaving(kept: selected, now: 'Z', edits: ['Z']), at('Z', 1));
      expect(
        afterLeaving(kept: selected, now: 'ОСВ1', edits: [TextEdit.backspace]),
        at('', 0),
      );
    });
    test('arrows, Home, End and Delete among the characters: as in the '
        'field, whether it took the characters or not (С7)', () {
      const ab = TextEditingValue(
        text: 'ab',
        selection: TextSelection.collapsed(offset: 2),
      );
      const left = TextEdit.left;
      // «12», ←, «x»: the field took nothing / took all.
      for (final now in ['ab', 'ab12x']) {
        expect(
          afterLeaving(kept: ab, now: now, edits: ['1', '2', left, 'x']),
          at('ab1x2', 4),
        );
      }
      expect(
        afterLeaving(
          kept: ab,
          now: 'ab12x',
          edits: ['1', '2', TextEdit.home, 'x'],
        ),
        at('xab12', 1),
      );
      expect(
        afterLeaving(
          kept: ab,
          now: 'ab12',
          edits: ['1', '2', left, left, TextEdit.delete],
        ),
        at('ab2', 2),
      );
      expect(
        afterLeaving(
          kept: ab,
          now: 'ab1',
          edits: [TextEdit.home, TextEdit.right, TextEdit.end, '1'],
        ),
        at('ab1', 3),
      );
    });
    test('nothing typed: the field as it was, its caret back', () {
      expect(afterLeaving(kept: kept, now: 'Склад', edits: const []), kept);
    });
    test('it changed some other way: it stays as it is', () {
      expect(afterLeaving(kept: kept, now: 'Інше', edits: ['1']), isNull);
      expect(afterLeaving(kept: kept, now: 'Ск9лад', edits: ['1']), isNull);
    });
  });

  testWidgets('Backspace while the panel over a dialog goes away: on what '
      'was typed then and on the text before it, in a field whose input is '
      'back already and in one whose input is not (Д6)', (tester) async {
    final app = await _pump(
      tester,
      window: const Size(1280, 700),
      extra: [shellTopBarAction.add(_dialogAction)],
    );
    await app.shell.keys.ctrlShift(LogicalKeyboardKey.f12);
    await app.screen
        .byKey(WidgetHarness.kind, const Key('test-dialog-field'))
        .focus();
    await app.screen.keys.typeText('Склад');
    final docks = app.shell.docks;
    final keys = app.screen.keys;
    // «12» and Backspace; the field took «12» itself (a browser).
    await keys.ctrlShift(LogicalKeyboardKey.keyL);
    await docks.pressKeyOnly(LogicalKeyboardKey.keyL);
    await tester.pump();
    await docks.typeOnly('1');
    await keys.typeAtCaret('1', settle: false);
    await docks.typeOnly('2');
    await keys.typeAtCaret('2', settle: false);
    await docks.pressOnly(LogicalKeyboardKey.backspace);
    await docks.settle();
    expect(_dialogText.text, 'Склад1');
    // Backspace alone when the field took nothing: it deletes the character
    // before it.
    await keys.ctrlShift(LogicalKeyboardKey.keyL);
    await docks.pressOnly(LogicalKeyboardKey.escape);
    await tester.pump();
    await docks.pressOnly(LogicalKeyboardKey.backspace);
    await docks.settle();
    expect(_dialogText.text, 'Склад');
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));
}
