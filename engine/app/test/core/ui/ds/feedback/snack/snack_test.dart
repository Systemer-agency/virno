import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/error_view/error_view.dart';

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
  group('snack bars', () {
    Future<void> show(
      WidgetTester tester,
      StatusTone tone, {
      SnackAction? action,
    }) async {
      await _pump(
        tester,
        Builder(
          builder: (context) => TextButton(
            onPressed: () =>
                showSnack(context, 'Повідомлення', tone: tone, action: action),
            child: const Text('Показати'),
          ),
        ),
      );
      await ScreenHarness(tester).first(ButtonHarness.kind).tap();
    }

    testWidgets('an error is red, success and warning their containers', (
      tester,
    ) async {
      for (final tone in [
        StatusTone.error,
        StatusTone.success,
        StatusTone.warning,
        StatusTone.info,
      ]) {
        await show(tester, tone);
        final bar = ScreenHarness(tester).snack;
        final scheme = bar.colorScheme;
        final expected = switch (tone) {
          StatusTone.error => scheme.error,
          StatusTone.success ||
          StatusTone.warning => scheme.toneContainer(tone),
          _ => null,
        };
        expect(bar.backgroundColor, expected, reason: tone.name);
        expect(
          bar.duration,
          tone == StatusTone.error ? DsSnack.error : DsSnack.plain,
        );
        // Counts the tone icon only; every snack bar also has «×».
        expect(
          [
            for (final i in bar.icons)
              if (i.icon != DsIcons.close) i,
          ],
          hasLength(tone == StatusTone.info ? 0 : 1),
          reason: tone.name,
        );
        ScaffoldMessenger.of(bar.element).removeCurrentSnackBar();
        await tester.pumpAndSettle();
      }
    });

    // A selectable message was a read-only text field in the semantics
    // tree, which the browser shows empty: a script and a screen reader
    // did not hear the error.
    for (final selectable in [false, true]) {
      testWidgets('a message is said in the semantics tree '
          '(selectable: $selectable)', (tester) async {
        await _pump(
          tester,
          Builder(
            builder: (context) => TextButton(
              onPressed: () => SnackHost.of(
                context,
              )!.show('Адреса: http://192.0.2.1:8080', selectable: selectable),
              child: const Text('Показати'),
            ),
          ),
        );
        final screen = ScreenHarness(tester);
        await screen.first(ButtonHarness.kind).tap();
        expect(screen.snack.spoken, contains('Адреса: http://192.0.2.1:8080'));
      });
    }

    testWidgets('an action is a button of the snack bar', (tester) async {
      var opened = 0;
      await show(
        tester,
        StatusTone.warning,
        action: SnackAction('Відкрити', () => opened++),
      );
      final bar = ScreenHarness(tester).snack;
      expect(bar.duration, DsSnack.withAction);
      await tester.pumpAndSettle();
      expect(bar.actionLabel, 'Відкрити');
      await bar.tapAction();
      expect(opened, 1);
    });

    // A SnackBar with an action persists unless told otherwise
    // (`persist ?? action != null` of material_ui). Without that override, a
    // message such as the one after printing would stay until clicked away,
    // with no «×».
    testWidgets(
      'a snack bar with an action goes by itself after its time and has «×»',
      (tester) async {
        await show(
          tester,
          StatusTone.info,
          action: SnackAction('Відкрити', () {}),
        );
        final screen = ScreenHarness(tester);
        await tester.pumpAndSettle();
        expect(screen.snackMessages, ['Повідомлення']);
        expect(screen.snack.closeButton, isShown);
        await tester.pump(DsSnack.withAction);
        await tester.pumpAndSettle();
        expect(screen.snackMessages, isEmpty);
      },
    );

    testWidgets('«×» closes a snack bar at once, with an action or not', (
      tester,
    ) async {
      for (final action in [null, SnackAction('Відкрити', () {})]) {
        await show(tester, StatusTone.success, action: action);
        final screen = ScreenHarness(tester);
        await tester.pumpAndSettle();
        await screen.snack.closeButton.tap();
        expect(screen.snackMessages, isEmpty, reason: '$action');
      }
    });

    group('Esc (SnackEscape)', () {
      Future<ScreenHarness> pumpEsc(
        WidgetTester tester, {
        VoidCallback? onPageEsc,
        VoidCallback? onDismiss,
      }) async {
        tester.view.physicalSize = const Size(1280, 700);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        await tester.pumpWidget(
          MaterialApp(
            theme: AppTheme.of(),
            builder: (context, child) => SnackEscape(child: child!),
            home: Scaffold(
              body: Builder(
                builder: (context) => CallbackShortcuts(
                  bindings: {
                    const SingleActivator(LogicalKeyboardKey.escape):
                        ?onPageEsc,
                  },
                  // An open menu or a list over a field: Esc of the app's
                  // shortcuts (DismissIntent) is theirs.
                  child: Actions(
                    actions: {
                      if (onDismiss != null)
                        DismissIntent: CallbackAction<DismissIntent>(
                          onInvoke: (_) {
                            onDismiss();
                            return null;
                          },
                        ),
                    },
                    child: Row(
                      children: [
                        TextButton(
                          key: const Key('show'),
                          autofocus: true,
                          onPressed: () => showSnack(
                            context,
                            'Друковану форму відкрито',
                            action: SnackAction('Відкрити', () {}),
                          ),
                          child: const Text('Показати'),
                        ),
                        TextButton(
                          key: const Key('dialog'),
                          onPressed: () => showDialog<void>(
                            context: context,
                            builder: (_) => const AlertDialog(
                              content: TextField(autofocus: true),
                            ),
                          ),
                          child: const Text('Діалог'),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        final screen = ScreenHarness(tester);
        await screen.byKey(ButtonHarness.kind, const Key('show')).tap();
        await tester.pumpAndSettle();
        return screen;
      }

      testWidgets('Esc closes the message shown when nothing else takes '
          'it; without a message it goes on', (tester) async {
        final screen = await pumpEsc(tester);
        final esc = screen.first(SnackEscapeHarness.kind);
        expect(screen.snackMessages, ['Друковану форму відкрито']);
        expect(await esc.escape(), isTrue);
        expect(screen.snackMessages, isEmpty);
        // Nothing to close, so the key is not consumed.
        expect(await esc.escape(), isFalse);
      });

      testWidgets('a page that takes Esc keeps it; a dialog closes first', (
        tester,
      ) async {
        var pageEsc = 0;
        final screen = await pumpEsc(tester, onPageEsc: () => pageEsc++);
        await screen.keys.escape();
        await tester.pumpAndSettle();
        expect(pageEsc, 1);
        expect(screen.snackMessages, ['Друковану форму відкрито']);

        await screen.byKey(ButtonHarness.kind, const Key('dialog')).tap();
        await tester.pumpAndSettle();
        final dialog = WidgetHarness.ofType<AlertDialog>();
        expect(screen.has(dialog), isTrue);
        await screen.keys.escape();
        await tester.pumpAndSettle();
        expect(screen.has(dialog), isFalse);
        expect(screen.snackMessages, ['Друковану форму відкрито']);
      });

      testWidgets('an open menu or list under the focus keeps its Esc '
          '(an enabled DismissIntent of the app shortcuts)', (tester) async {
        var dismissed = 0;
        final screen = await pumpEsc(tester, onDismiss: () => dismissed++);
        await screen.keys.escape();
        await tester.pumpAndSettle();
        expect(dismissed, 1);
        expect(screen.snackMessages, ['Друковану форму відкрито']);
      });
    });

    testWidgets('showErrorSnack and showInfoSnack go through showSnack', (
      tester,
    ) async {
      await _pump(
        tester,
        Builder(
          builder: (context) => Row(
            children: [
              TextButton(
                onPressed: () => showErrorSnack(context, const UserError('Ні')),
                child: const Text('Помилка'),
              ),
              TextButton(
                onPressed: () => showInfoSnack(context, 'Записано'),
                child: const Text('Інфо'),
              ),
            ],
          ),
        ),
      );
      final screen = ScreenHarness(tester);
      // «Помилка» is the first of the two buttons.
      final error = screen.at(ButtonHarness.kind, 0);
      expect(error.label, 'Помилка');
      await error.tap();
      final scheme = screen.snack.colorScheme;
      expect(screen.snack.backgroundColor, scheme.error);
      expect(screen, showsText('Ні'));
    });
  });

  // A snack bar on a phone would cover the buttons and fields at the bottom of
  // the page for seconds. So there the message is a strip at the top of the
  // window, over the page: nothing on the page moves, and what is at the bottom
  // can be tapped.
  group('on a phone', () {
    Future<ScreenHarness> pumpPhone(
      WidgetTester tester, {
      required void Function(BuildContext context) onShow,
      VoidCallback? onBottom,
      Size window = const Size(390, 844),
    }) async {
      tester.view.physicalSize = window;
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: AppTheme.of(),
          home: Scaffold(
            body: Builder(
              builder: (context) => Column(
                children: [
                  // The top bar of the program, which a message covers.
                  const SizedBox(height: DsSize.topBar),
                  TextButton(
                    key: const Key('show'),
                    onPressed: () => onShow(context),
                    child: const Text('Показати'),
                  ),
                  const Expanded(child: SizedBox()),
                  TextButton(
                    key: const Key('bottom'),
                    onPressed: onBottom,
                    child: const Text('Внизу'),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      final screen = ScreenHarness(tester);
      final button = screen.byKey(ButtonHarness.kind, const Key('show'));
      final before = button.rect;
      await button.tap();
      expect(button.rect, before, reason: 'the page does not move');
      return screen;
    }

    testWidgets('the message is a strip on top; the button at the bottom '
        'stays in view and takes a finger at once', (tester) async {
      var pressed = 0;
      final screen = await pumpPhone(
        tester,
        onShow: (context) => showSnack(
          context,
          'Ручний запис за листопад збережено',
          tone: StatusTone.success,
        ),
        onBottom: () => pressed++,
      );
      final snack = screen.snack;
      expect(snack.isOnTop, isTrue);
      expect(snack.message, 'Ручний запис за листопад збережено');
      expect(snack.duration, DsSnack.plain);
      expect(
        snack.backgroundColor,
        snack.colorScheme.toneContainer(StatusTone.success),
      );
      expect(snack.rect.top, 0);
      final bottom = screen.byKey(ButtonHarness.kind, const Key('bottom'));
      expect(bottom.rect.bottom, lessThanOrEqualTo(844));
      expect(bottom.rect.overlaps(snack.rect), isFalse);
      await bottom.touch();
      expect(pressed, 1);
      expect(screen.snackMessages, ['Ручний запис за листопад збережено']);
    });

    testWidgets('a phone on its side (844×390, lower than '
        'DsBreakpoint.compactHeight) has the strip on top too', (tester) async {
      final screen = await pumpPhone(
        tester,
        window: const Size(844, 390),
        onShow: (context) => showInfoSnack(context, 'Документ записано'),
      );
      final snack = screen.snack;
      expect(snack.isOnTop, isTrue);
      expect(snack.rect.top, 0);
      expect(
        snack.rect.overlaps(
          screen.byKey(ButtonHarness.kind, const Key('bottom')).rect,
        ),
        isFalse,
      );
    });

    testWidgets('a tablet on its side (1180×820) keeps the bar at the '
        'bottom', (tester) async {
      final screen = await pumpPhone(
        tester,
        window: const Size(1180, 820),
        onShow: (context) => showInfoSnack(context, 'Документ записано'),
      );
      expect(screen.snack.isOnTop, isFalse);
      expect(screen.snackMessages, ['Документ записано']);
    });

    testWidgets('it goes by itself after the time of a snack bar; «×» '
        'closes it at once', (tester) async {
      final screen = await pumpPhone(
        tester,
        onShow: (context) => showInfoSnack(context, 'Документ записано'),
      );
      expect(screen.snackMessages, ['Документ записано']);
      await tester.pump(DsSnack.plain);
      await tester.pumpAndSettle();
      expect(screen.snackMessages, isEmpty);

      await screen.byKey(ButtonHarness.kind, const Key('show')).tap();
      expect(screen.snack.isOnTop, isTrue);
      await screen.snack.closeButton.touch();
      expect(screen.snackMessages, isEmpty);
    });

    testWidgets('an action is a button of the strip; an error is said in '
        'the semantics tree', (tester) async {
      var opened = 0;
      var screen = await pumpPhone(
        tester,
        onShow: (context) => showSnack(
          context,
          'Звіт сформовано',
          action: SnackAction('Відкрити', () => opened++),
        ),
      );
      expect(screen.snack.duration, DsSnack.withAction);
      expect(screen.snack.actionLabel, 'Відкрити');
      await screen.snack.tapAction();
      expect(opened, 1);
      expect(screen.snackMessages, isEmpty);

      screen = await pumpPhone(
        tester,
        onShow: (context) => showErrorSnack(context, const UserError('Ні')),
      );
      expect(screen.snack.backgroundColor, screen.snack.colorScheme.error);
      expect(screen.snack.duration, DsSnack.error);
      expect(screen.snack.spoken, contains('Ні'));
    });

    testWidgets('a message of one line lies over the bar of the program '
        'only, right of «☰»', (tester) async {
      final screen = await pumpPhone(
        tester,
        onShow: (context) =>
            showSnack(context, 'Записано', tone: StatusTone.success),
      );
      final strip = screen.snack.stripRect;
      expect(strip.left, greaterThanOrEqualTo(DsSize.topBar));
      expect(strip.bottom, lessThanOrEqualTo(DsSize.topBar));
    });

    // The second press is of a button right under the bar of the program, while
    // the first message is shown: the strip does not take it.
    testWidgets('a new message takes the place of the one shown', (
      tester,
    ) async {
      var n = 0;
      final screen = await pumpPhone(
        tester,
        onShow: (context) => showInfoSnack(context, 'Повідомлення ${++n}'),
      );
      await screen.byKey(ButtonHarness.kind, const Key('show')).tap();
      expect(screen.snackMessages, ['Повідомлення 2']);
    });
  });
}
