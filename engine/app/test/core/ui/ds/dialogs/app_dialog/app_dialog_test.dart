// Guards the design system's dialogs («Діалоги»): the standard sizes follow the
// window, the action row keeps one order (dismiss first, primary last), Esc
// closes with `null`, Enter presses the focused button, Ctrl+Enter submits, and
// the standard flows (confirmation, unsaved changes, drill menu, month picker)
// respond as the keyboard standard says.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// The answer of the last dialog opened by [_open]; `#open` while it is
/// still on screen.
Object? _answer;

Future<void> _pump(
  WidgetTester tester, {
  Size window = const Size(1600, 1000),
  bool web = false,
}) {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  _answer = null;
  return tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      // The web maps the arrows to scrolling.
      shortcuts: web
          ? {
              ...WidgetsApp.defaultShortcuts,
              const SingleActivator(LogicalKeyboardKey.arrowUp):
                  const ScrollIntent(direction: AxisDirection.up),
              const SingleActivator(LogicalKeyboardKey.arrowDown):
                  const ScrollIntent(direction: AxisDirection.down),
            }
          : null,
      home: const Scaffold(body: SizedBox.expand()),
    ),
  );
}

BuildContext _context(WidgetTester tester) =>
    ScreenHarness(tester).first(WidgetHarness.ofType<Scaffold>()).element;

/// Opens [future] (a `show…` call) and keeps its answer in [_answer].
Future<void> _open<T>(WidgetTester tester, Future<T?> future) async {
  _answer = #open;
  future.then((v) => _answer = v).ignore();
  await tester.pumpAndSettle();
}

Future<void> _show(WidgetTester tester, WidgetBuilder builder) =>
    _open(tester, showAppDialog<Object>(_context(tester), builder: builder));

Widget _body([double height = 40]) => SizedBox(height: height);

/// The window of the dialog [key]: its Material sheet (the `Dialog`
/// widget itself spans the screen to centre it).
Rect _sheet(WidgetTester tester, Key key) =>
    ScreenHarness(tester).byKey(AppDialogHarness.kind, key).frameRect;

Size _dialogSize(WidgetTester tester, Key key) => _sheet(tester, key).size;

/// The widget with [key] itself.
WidgetHarness _keyed(WidgetTester tester, Key key) =>
    ScreenHarness(tester).byKey(WidgetHarness.kind, key);

/// How many Material `Dialog`s are on the screen.
int _dialogs(WidgetTester tester) =>
    ScreenHarness(tester).count(WidgetHarness.ofType<Dialog>());

void main() {
  group('sizes', () {
    testWidgets('small and medium have their width and the content height', (
      tester,
    ) async {
      await _pump(tester);
      for (final (size, width) in [
        (DialogSize.small, 400.0),
        (DialogSize.medium, 560.0),
      ]) {
        await _show(
          tester,
          (_) => AppDialog(
            key: const Key('d'),
            title: 'Діалог',
            size: size,
            child: _body(),
          ),
        );
        final box = _dialogSize(tester, const Key('d'));
        expect(box.width, width, reason: '$size');
        expect(box.height, lessThan(200), reason: '$size follows the content');
        await HarnessKeyboard(tester).escape();
      }
    });

    testWidgets('a content-high dialog stops at 85 % of the window and '
        'scrolls', (tester) async {
      await _pump(tester);
      await _show(
        tester,
        (_) =>
            AppDialog(key: const Key('d'), title: 'Довгий', child: _body(3000)),
      );
      expect(_dialogSize(tester, const Key('d')).height, 850);
      expect(tester.takeException(), isNull);
      expect(
        _keyed(
          tester,
          const Key('d'),
        ).count(WidgetHarness.ofType<SingleChildScrollView>()),
        1,
      );
    });

    testWidgets('large is a share of the window, capped; full is the window', (
      tester,
    ) async {
      await _pump(tester);
      await _show(
        tester,
        (_) => AppDialog(
          key: const Key('d'),
          title: 'Список',
          size: DialogSize.large,
          child: const SizedBox.expand(),
        ),
      );
      expect(_dialogSize(tester, const Key('d')), const Size(1100, 850));
      await HarnessKeyboard(tester).escape();

      await _show(
        tester,
        (_) => const AppDialog.frame(
          key: Key('d'),
          size: DialogSize.full,
          child: SizedBox.expand(),
        ),
      );
      expect(_dialogSize(tester, const Key('d')), const Size(1600, 1000));
    });

    testWidgets('large follows a small window', (tester) async {
      await _pump(tester, window: const Size(1000, 600));
      await _show(
        tester,
        (_) => AppDialog(
          key: const Key('d'),
          title: 'Список',
          size: DialogSize.large,
          child: const SizedBox.expand(),
        ),
      );
      expect(_dialogSize(tester, const Key('d')), const Size(800, 510));
    });

    testWidgets('nothing overflows a window narrower than the dialog', (
      tester,
    ) async {
      // The narrowest window that is not a phone (on a phone the dialog is
      // a page: the group «a phone»).
      await _pump(tester, window: const Size(DsBreakpoint.phone, 500));
      await _show(
        tester,
        (_) => AppDialog(
          key: const Key('d'),
          title: 'Вузьке вікно',
          size: DialogSize.medium,
          actions: [TextButton(onPressed: () {}, child: const Text('Друга'))],
          primary: DialogPrimary.button(
            onPressed: () {},
            label: const Text('Головна'),
          ),
          child: _body(),
        ),
      );
      expect(
        _dialogSize(tester, const Key('d')).width,
        DsBreakpoint.phone - 2 * DialogSize.inset,
      );
      expect(tester.takeException(), isNull);
    });

    // The floating label of the first outlined field sits above the field's
    // box, and a body that scrolls must not clip it at its top edge (as in
    // «Нова база», where the demo template makes the list long).
    for (final (name, size, dividers) in [
      ('without lines', DialogSize.medium, false),
      ('with lines', DialogSize.medium, true),
      ('small', DialogSize.small, false),
    ]) {
      testWidgets('the label of the first field is whole when the body '
          'scrolls ($name)', (tester) async {
        await _pump(tester, window: const Size(1280, 700));
        await _show(
          tester,
          (_) => AppDialog(
            key: const Key('d'),
            title: 'Нова база',
            size: size,
            dividers: dividers,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                const TextField(
                  decoration: InputDecoration(labelText: 'Назва'),
                ),
                _body(2000),
              ],
            ),
          ),
        );
        final d = ScreenHarness(tester)
            .byKey(AppDialogHarness.kind, const Key('d'));
        final viewport = d.bodyViewport;
        expect(viewport, isNotNull, reason: 'the body scrolls');
        final label = d.labelRect('Назва');
        expect(
          label.top,
          greaterThanOrEqualTo(viewport!.top),
          reason: 'the floating label is inside the scroll area',
        );
      });
    }
  });

  group('buttons', () {
    testWidgets('dismiss first, secondary actions, primary last at the right '
        'edge; the key lies on the Material dialog', (tester) async {
      await _pump(tester);
      await _show(
        tester,
        (_) => AppDialog(
          key: const Key('d'),
          title: 'Порядок',
          dismissKey: const Key('dismiss'),
          actions: [
            OutlinedButton(
              key: const Key('second'),
              onPressed: () {},
              child: const Text('Друга'),
            ),
          ],
          primary: DialogPrimary.button(
            key: const Key('primary'),
            onPressed: () {},
            label: const Text('Головна'),
          ),
          child: _body(),
        ),
      );
      final screen = ScreenHarness(tester);
      expect(_dialogs(tester), 1);
      expect(_keyed(tester, const Key('d')).widgetAs<Widget>(), isA<Dialog>());
      expect(
        _keyed(tester, const Key('dismiss')).widgetAs<Widget>(),
        isA<TextButton>(),
      );
      expect(screen, showsText('Скасувати'));
      final x = [
        for (final k in ['dismiss', 'second', 'primary'])
          _keyed(tester, Key(k)).rect.left,
      ];
      expect(x, orderedEquals([...x]..sort()));
      final dialogRight = _sheet(tester, const Key('d')).right;
      expect(
        dialogRight - _keyed(tester, const Key('primary')).rect.right,
        DsDialog.padding,
      );
      // All buttons of the row are on one line and as high as a field.
      final y = {
        for (final k in ['dismiss', 'second', 'primary'])
          _keyed(tester, Key(k)).center.dy,
      };
      expect(y, hasLength(1));
      expect(_keyed(tester, const Key('primary')).size.height, DsSize.button);
    });

    testWidgets('an informational dialog: «Закрити» has the focus, Enter '
        'closes it with the dismiss result', (tester) async {
      await _pump(tester);
      await _show(
        tester,
        (_) => AppDialog(
          title: 'Результат',
          dismiss: DialogDismiss.close,
          dismissResult: 'closed',
          child: _body(),
        ),
      );
      final closeButtons = ScreenHarness(tester)
          .all(ButtonHarness.kind)
          .where((b) => b.look == ButtonLook.text && b.label == 'Закрити');
      expect(closeButtons, hasLength(1));
      expect(ScreenHarness(tester).dialog.dismissButton.label, 'Закрити');
      await HarnessKeyboard(tester).enter();
      expect(_dialogs(tester), 0);
      expect(_answer, 'closed');
    });

    testWidgets('Esc closes with null; the close icon pops the dismiss '
        'result', (tester) async {
      await _pump(tester);
      await _show(
        tester,
        (_) => AppDialog(
          title: 'Перегляд',
          size: DialogSize.large,
          closeButton: true,
          dismiss: DialogDismiss.close,
          dismissResult: false,
          child: const SizedBox.expand(),
        ),
      );
      await HarnessKeyboard(tester).escape();
      expect(_dialogs(tester), 0);
      expect(_answer, isNull);

      await _show(
        tester,
        (_) => AppDialog(
          title: 'Перегляд',
          size: DialogSize.large,
          closeButton: true,
          dismissResult: false,
          child: const SizedBox.expand(),
        ),
      );
      expect(ScreenHarness(tester), showsTooltip('Закрити (Esc)'));
      await ScreenHarness(tester).dialog.closeButton.tap();
      expect(_answer, false);
    });

    testWidgets('Ctrl+Enter presses the main button from a field of the '
        'dialog; Enter in a field does not', (tester) async {
      await _pump(tester);
      var submitted = 0;
      await _show(
        tester,
        (context) => AppDialog(
          title: 'Поля',
          primary: DialogPrimary.button(
            onPressed: () => submitted++,
            label: const Text('Записати'),
          ),
          child: const TextField(autofocus: true),
        ),
      );
      await HarnessKeyboard(tester).enter();
      expect(submitted, 0);
      await HarnessKeyboard(tester)
          .chord([LogicalKeyboardKey.controlLeft], LogicalKeyboardKey.enter);
      expect(submitted, 1);
    });

    testWidgets('Ctrl+Enter never presses a dangerous main button; a typed '
        'confirmation is pressed once the name matches', (tester) async {
      await _pump(tester);
      var pressed = 0;
      await _show(
        tester,
        (context) => AppDialog(
          title: 'Видалити?',
          primary: DialogPrimary.dangerous(
            onPressed: () => pressed++,
            label: const Text('Видалити'),
          ),
          child: const TextField(autofocus: true),
        ),
      );
      await HarnessKeyboard(tester)
          .chord([LogicalKeyboardKey.controlLeft], LogicalKeyboardKey.enter);
      expect(pressed, 0);
      await ScreenHarness(tester).dialog.dismissButton.tap();

      await _show(
        tester,
        (context) => AppDialog(
          title: 'Видалити базу?',
          primary: DialogPrimary.dangerous(
            typedConfirmation: true,
            onPressed: () => pressed++,
            label: const Text('Видалити'),
          ),
          child: const TextField(autofocus: true),
        ),
      );
      await HarnessKeyboard(tester)
          .chord([LogicalKeyboardKey.controlLeft], LogicalKeyboardKey.enter);
      expect(pressed, 1);
    });

    testWidgets('Ctrl+Enter on a disabled main button says why; the title is '
        'the heading of the dialog', (tester) async {
      await _pump(tester);
      await _show(
        tester,
        (context) => const AppDialog(
          title: 'Період',
          primary: DialogPrimary.button(
            onPressed: null,
            disabledReason: 'Оберіть період',
            label: Text('Застосувати'),
          ),
          child: TextField(autofocus: true),
        ),
      );
      expect(ScreenHarness(tester).dialog.heading, 'Період');
      await HarnessKeyboard(tester)
          .chord([LogicalKeyboardKey.controlLeft], LogicalKeyboardKey.enter);
      expect(ScreenHarness(tester), showsText('Оберіть період'));
    });

    testWidgets('a disabled dismiss does not close the dialog', (tester) async {
      await _pump(tester);
      await _show(
        tester,
        (_) => AppDialog(
          title: 'Запис',
          dismissKey: const Key('dismiss'),
          dismissEnabled: false,
          child: _body(),
        ),
      );
      final dismiss = _keyed(tester, const Key('dismiss'));
      expect(dismiss.widgetAs<TextButton>().onPressed, isNull);
      expect(
        ScreenHarness(tester).button(const Key('dismiss')).isEnabled,
        isFalse,
      );
    });
  });
  group('a phone', () {
    /// A dialog with every part: header commands, secondary actions, the
    /// primary action, a footer and a field.
    AppDialog form(BuildContext _) => AppDialog(
      key: const Key('d'),
      title: 'Нова ставка податку',
      dismissKey: const Key('dismiss'),
      dismissResult: 'cancelled',
      headerActions: [
        TextButton(
          key: const Key('copy'),
          onPressed: () {},
          child: const Text('Копіювати'),
        ),
      ],
      actions: [
        OutlinedButton(
          key: const Key('second'),
          onPressed: () {},
          child: const Text('Друга'),
        ),
      ],
      primary: DialogPrimary.button(
        key: const Key('primary'),
        onPressed: () {},
        label: const Text('Записати'),
      ),
      footer: const Text('Стан запису', key: Key('footer')),
      child: const TextField(
        key: Key('field'),
        decoration: InputDecoration(labelText: 'Назва'),
      ),
    );

    testWidgets('a dialog is a page: «Назад» and the title on top, the '
        'commands at the bottom, the primary last at the right', (
      tester,
    ) async {
      await _pump(tester, window: WindowSize.phone);
      await _show(tester, form);
      final dialog = ScreenHarness(tester).dialog;
      expect(dialog.isPage, isTrue);
      expect(dialog.title, 'Нова ставка податку');
      // «Назад» is the dismiss button: its label is the tooltip, its key
      // and `action:dismiss` go with it.
      final back = dialog.dismissButton;
      expect(back.look, ButtonLook.icon);
      expect(back.tooltip, 'Скасувати');
      expect(_keyed(tester, const Key('dismiss')).rect, back.rect);
      expect(back.rect.top, lessThan(DsPage.titleBarHeight));
      expect(back.rect.left, lessThan(DsPage.titleBarHeight));
      expect(ScreenHarness(tester), isNot(showsText('Скасувати')));
      // The header commands move to the bottom, next to the actions.
      final copy = _keyed(tester, const Key('copy')).rect;
      final second = _keyed(tester, const Key('second')).rect;
      final primary = _keyed(tester, const Key('primary')).rect;
      for (final r in [copy, second, primary]) {
        expect(r.bottom, greaterThan(WindowSize.phone.height - 120));
      }
      // The buttons keep their reading order: a row that does not fit wraps,
      // and the primary stays last.
      bool before(Rect a, Rect b) =>
          a.top < b.top || (a.top == b.top && a.left < b.left);
      expect(before(copy, second), isTrue);
      expect(before(second, primary), isTrue);
      expect(WindowSize.phone.width - primary.right, DsPage.gutter);
      expect(
        _keyed(tester, const Key('footer')).rect.bottom,
        lessThanOrEqualTo(primary.top),
      );
      expect(tester.takeException(), isNull);

      await back.tap();
      expect(_dialogs(tester), 0);
      expect(_answer, 'cancelled');
    });

    testWidgets('a question stays a window in the middle: a confirmation, a '
        'small dialog', (tester) async {
      await _pump(tester, window: WindowSize.phone);
      await _open(
        tester,
        showConfirmDialog(
          _context(tester),
          title: 'Видалити рядок?',
          message: 'Рядок зникне з документа.',
          confirmLabel: 'Видалити',
        ),
      );
      var dialog = ScreenHarness(tester).dialog;
      expect(dialog.isPage, isFalse);
      expect(
        dialog.frameRect.width,
        WindowSize.phone.width - 2 * DialogSize.inset,
      );
      expect(dialog.dismissButton.label, 'Скасувати');
      await dialog.close();

      await _show(
        tester,
        (_) =>
            AppDialog(title: 'Назва', size: DialogSize.small, child: _body()),
      );
      dialog = ScreenHarness(tester).dialog;
      expect(dialog.isPage, isFalse);
      expect(dialog.dismissButton.look, ButtonLook.text);
    });

    testWidgets('a phone held landscape is a page too; a tablet keeps the '
        'window', (tester) async {
      for (final (window, page) in [
        (WindowSize.phoneLandscape, true),
        (WindowSize.tablet, false),
        (WindowSize.tabletLandscape, false),
      ]) {
        await _pump(tester, window: window);
        await _show(tester, form);
        final dialog = ScreenHarness(tester).dialog;
        expect(dialog.isPage, page, reason: '$window');
        if (!page) {
          expect(
            dialog.frameRect.width,
            DialogSize.medium.maxWidth,
            reason: '$window',
          );
          expect(dialog.dismissButton.look, ButtonLook.text);
        }
        await dialog.close();
      }
    });

    testWidgets('what is typed and the focus survive turning the phone', (
      tester,
    ) async {
      await _pump(tester, window: WindowSize.phone);
      await _show(tester, form);
      final field = ScreenHarness(tester).dialog.textFieldLabelled('Назва');
      await field.focus();
      await field.typeText('ПДВ 20 %');
      for (final (window, page) in [
        (WindowSize.phoneLandscape, true),
        (WindowSize.tabletLandscape, false),
        (WindowSize.phone, true),
      ]) {
        tester.view.physicalSize = window;
        await field.settle();
        expect(ScreenHarness(tester).dialog.isPage, page, reason: '$window');
        expect(field.text, 'ПДВ 20 %', reason: '$window');
        expect(field.hasFocus, isTrue, reason: '$window');
      }
    });

    testWidgets('a frame (content with its own header) fills the phone', (
      tester,
    ) async {
      await _pump(tester, window: WindowSize.phone);
      await _show(
        tester,
        (_) => const AppDialog.frame(key: Key('d'), child: SizedBox.expand()),
      );
      expect(_sheet(tester, const Key('d')), Offset.zero & WindowSize.phone);
    });
  });
}
