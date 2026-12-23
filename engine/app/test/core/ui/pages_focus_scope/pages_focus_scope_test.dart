// Tests that an arriving page does not take the keyboard from a text field
// outside the pages: the field keeps the focus and every key, never losing the
// focus even for a moment, so its input stays open. For a short while the new
// page takes nothing by itself (neither through its autofocus nor by its table
// once the rows have come). The user moves on with a click, Tab or a key that
// types nothing. In other cases (a field of the page that goes away, a button
// outside the pages, a dialog opened from a page) the focus moves as usual.
//
// The test's pages and panel are made up: a shell with the page navigator and a
// panel beside it, as `AppShell` holds the panel of a module. The web engine
// itself is not part of `flutter_test`, so the browser driver of the sessions
// checks typing across pages live.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/page_transition/page_transition.dart';
import 'package:oblik/core/ui/pages_focus_scope/pages_focus_scope.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';
import 'pages_focus_scope_harness.dart';

/// The focus node of the panel's field; [_panelLosses] counts how many times it
/// lost the focus.
late FocusNode _panelFocus;
var _panelLosses = 0;

/// The table of page «Б»: it takes the focus once its rows have come (200 ms
/// after the page), as the journal and the report do.
late FocusNode _table;

/// Closes the dialog of page «А» the way the program does on its own, with no
/// key or click (a server response that ends it).
VoidCallback? _closeDialog;

GoRouter _router() => GoRouter(
  initialLocation: '/a',
  routes: [
    ShellRoute(
      builder: (context, state, child) => Scaffold(
        body: Row(
          children: [
            Expanded(child: PagesFocusScope(child: child)),
            SizedBox(
              width: 240,
              child: Column(
                children: [
                  TextField(
                    key: const Key('panel-field'),
                    focusNode: _panelFocus,
                  ),
                  // Opens the page «Б», as «Відкрити документ» of the panel
                  // «Помічник» does a dialog over the shell with a search
                  // field: Enter picks the page «Б» and closes it, as Ctrl+K
                  // does.
                  TextButton(
                    key: const Key('palette-button'),
                    onPressed: () => showDialog<void>(
                      context: context,
                      builder: (dialog) => AlertDialog(
                        content: TextField(
                          key: const Key('palette-field'),
                          autofocus: true,
                          onSubmitted: (_) {
                            Navigator.of(dialog).pop();
                            GoRouter.of(context).go('/b');
                          },
                        ),
                      ),
                    ),
                    child: const Text('Палітра'),
                  ),
                  TextButton(
                    key: const Key('panel-button'),
                    onPressed: () => GoRouter.of(context).go('/b'),
                    child: const Text('Відкрити сторінку'),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
      routes: [
        GoRoute(
          path: '/a',
          pageBuilder: (context, state) => const MenuPage(child: _PageA()),
        ),
        GoRoute(path: '/b', builder: (context, state) => const _PageB()),
      ],
    ),
  ],
);

/// A section page: a field and a button that opens a dialog with a field.
class _PageA extends StatelessWidget {
  const _PageA();

  @override
  Widget build(BuildContext context) => Column(
    children: [
      const TextField(key: Key('a-field')),
      TextButton(
        key: const Key('a-dialog'),
        onPressed: () => showDialog<void>(
          context: context,
          builder: (context) {
            _closeDialog = () => Navigator.of(context).pop();
            return AlertDialog(
              content: const TextField(
                key: Key('dialog-field'),
                autofocus: true,
              ),
              actions: [
                TextButton(
                  key: const Key('dialog-close'),
                  onPressed: () => Navigator.of(context).pop(),
                  child: const Text('Закрити'),
                ),
              ],
            );
          },
        ),
        child: const Text('Діалог'),
      ),
    ],
  );
}

/// The page of an object: a field that takes the focus by autofocus, a table
/// that takes it once its rows have come, and a button that is enabled then.
class _PageB extends StatefulWidget {
  const _PageB();

  @override
  State<_PageB> createState() => _PageBState();
}

class _PageBState extends State<_PageB> {
  bool _rows = false;
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    _timer = Timer(const Duration(milliseconds: 200), () {
      if (!mounted) return;
      setState(() => _rows = true);
      _table.requestFocus();
    });
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Material(
    child: Column(
      children: [
        const TextField(key: Key('b-field'), autofocus: true),
        Focus(
          key: const Key('b-table'),
          focusNode: _table,
          child: const SizedBox(height: 40, width: 200),
        ),
        ElevatedButton(
          key: const Key('b-button'),
          onPressed: _rows ? () {} : null,
          child: const Text('Провести'),
        ),
      ],
    ),
  );
}

Future<GoRouter> _pump(WidgetTester tester) async {
  _panelFocus = FocusNode(debugLabel: 'panel');
  _panelLosses = 0;
  var had = false;
  _panelFocus.addListener(() {
    if (had && !_panelFocus.hasFocus) _panelLosses++;
    had = _panelFocus.hasFocus;
  });
  _table = FocusNode(debugLabel: 'table');
  _closeDialog = null;
  addTearDown(_panelFocus.dispose);
  addTearDown(_table.dispose);
  final router = _router();
  addTearDown(router.dispose);
  await tester.pumpWidget(MaterialApp.router(routerConfig: router));
  await tester.pumpAndSettle();
  return router;
}

void main() {
  late ScreenHarness screen;
  TextFieldHarness field(String key) =>
      screen.byKey(TextFieldHarness.kind, Key(key));
  PagesFocusScopeHarness pages() => screen.single(PagesFocusScopeHarness.kind);

  setUp(() => HarnessSettle.reset());

  testWidgets('a page comes while the person types in the panel: the field '
      'keeps the focus all along and every key; the page takes nothing by '
      'itself — neither its autofocus nor its table', (tester) async {
    final router = await _pump(tester);
    screen = ScreenHarness(tester);
    await field('panel-field').tap();
    await screen.keys.typeAtCaret('Скіль', settle: false);
    router.go('/b');
    await tester.pump();
    await screen.keys.typeAtCaret('ки ка', settle: false);
    await tester.pump(const Duration(milliseconds: 100));
    expect(pages().keeping, isTrue);
    await screen.keys.typeAtCaret('ви', settle: false);
    // The table rows arrive (200 ms), and the table asks for the focus.
    await tester.pump(const Duration(milliseconds: 300));
    await screen.keys.typeAtCaret(' зараз', settle: false);
    await tester.pumpAndSettle();
    expect(router.state.uri.path, '/b');
    expect(field('panel-field').text, 'Скільки кави зараз');
    expect(field('panel-field').hasFocus, isTrue);
    expect(_panelLosses, 0, reason: 'the field lost the focus for a moment');
    expect(field('b-field').hasFocus, isFalse);
    expect(_table.hasFocus, isFalse);
    expect(pages().pagesHaveFocus, isFalse);
  });

  testWidgets('after the moment the page takes the focus again, and a button '
      'enabled meanwhile is focusable for a screen reader', (tester) async {
    final router = await _pump(tester);
    screen = ScreenHarness(tester);
    await field('panel-field').tap();
    await screen.keys.typeAtCaret('а', settle: false);
    router.go('/b');
    await tester.pump(const Duration(milliseconds: 300));
    // The rows have come, and the button is enabled while the pages are still
    // kept from taking the focus.
    await tester.pump(const Duration(milliseconds: 300));
    expect(pages().keeping, isTrue);
    await tester.pump(PagesFocusScope.holdFor);
    await tester.pumpAndSettle();
    expect(pages().keeping, isFalse);
    expect(field('panel-field').hasFocus, isTrue);
    expect(pages().focusableInSemantics(const Key('b-button')), isTrue);
    _table.requestFocus();
    await tester.pump();
    expect(_table.hasFocus, isTrue);
  });

  testWidgets('a click into the new page: its field takes the keyboard at '
      'once; Tab ends the moment too', (tester) async {
    final router = await _pump(tester);
    screen = ScreenHarness(tester);
    await field('panel-field').tap();
    await screen.keys.typeAtCaret('а', settle: false);
    router.go('/b');
    await tester.pump();
    // The page has finished its transition, but the pages are still kept from
    // taking the focus.
    await tester.pump(const Duration(milliseconds: 400));
    expect(pages().keeping, isTrue);
    await field('b-field').tap();
    expect(field('b-field').hasFocus, isTrue);
    expect(pages().keeping, isFalse);

    router.go('/a');
    await tester.pumpAndSettle();
    await field('panel-field').tap();
    await screen.keys.typeAtCaret('б', settle: false);
    router.go('/b');
    await tester.pump(const Duration(milliseconds: 50));
    expect(pages().keeping, isTrue);
    await screen.keys.tab();
    expect(pages().keeping, isFalse);
  });

  testWidgets('typed, then a click on a button of the panel that opens a '
      'page (or a key that types nothing): the page is the person\'s and '
      'takes the keyboard, as before', (tester) async {
    final router = await _pump(tester);
    screen = ScreenHarness(tester);
    await field('panel-field').tap();
    await screen.keys.typeAtCaret('питання');
    await screen.byKey(ButtonHarness.kind, const Key('panel-button')).tap();
    expect(router.state.uri.path, '/b');
    expect(pages().keeping, isFalse);
    expect(pages().pagesHaveFocus, isTrue);
    expect(field('panel-field').text, 'питання');

    router.go('/a');
    await tester.pumpAndSettle();
    await field('panel-field').tap();
    await screen.keys.typeAtCaret('ще');
    await screen.keys.press(LogicalKeyboardKey.enter);
    router.go('/b');
    await tester.pumpAndSettle();
    expect(pages().keeping, isFalse);
    expect(pages().pagesHaveFocus, isTrue);
  });

  testWidgets('a field of the page that goes away: the new page takes the '
      'keyboard, as before', (tester) async {
    final router = await _pump(tester);
    screen = ScreenHarness(tester);
    await field('a-field').tap();
    router.go('/b');
    await tester.pumpAndSettle();
    expect(pages().keeping, isFalse);
    expect(pages().pagesHaveFocus, isTrue);
    expect(field('panel-field').hasFocus, isFalse);
  });

  testWidgets('a button outside the pages (no text field): the new page takes '
      'the keyboard, as before', (tester) async {
    final router = await _pump(tester);
    screen = ScreenHarness(tester);
    await field('panel-field').tap();
    await screen.keys.press(LogicalKeyboardKey.tab);
    expect(field('panel-field').hasFocus, isFalse);
    router.go('/b');
    await tester.pumpAndSettle();
    expect(pages().keeping, isFalse);
    expect(pages().pagesHaveFocus, isTrue);
  });

  testWidgets('a dialog opened from a field of a page: its own field takes the '
      'keyboard, and closing it gives the keyboard back to the field of the '
      'page', (tester) async {
    await _pump(tester);
    screen = ScreenHarness(tester);
    await field('a-field').tap();
    await screen.byKey(ButtonHarness.kind, const Key('a-dialog')).tap();
    expect(field('dialog-field').hasFocus, isTrue);
    await screen.keys.typeAtCaret('x');
    expect(field('dialog-field').text, 'x');
    await screen.byKey(ButtonHarness.kind, const Key('dialog-close')).tap();
    expect(field('a-field').hasFocus, isTrue);
    expect(pages().keeping, isFalse);
  });

  testWidgets(
    'a page that comes under a dialog does not take the keyboard from '
    'the field of the dialog',
    (tester) async {
      final router = await _pump(tester);
      screen = ScreenHarness(tester);
      await screen.byKey(ButtonHarness.kind, const Key('a-dialog')).tap();
      await screen.keys.typeAtCaret('ab', settle: false);
      router.go('/b');
      await tester.pump();
      await screen.keys.typeAtCaret('cd', settle: false);
      await tester.pump(const Duration(milliseconds: 300));
      expect(field('dialog-field').hasFocus, isTrue);
      expect(field('dialog-field').text, 'abcd');
    },
  );

  testWidgets(
    'a page came under a dialog while the person typed in it; Esc closes the dialog within the moment: the keyboard goes to the new page',
    (tester) async {
      final router = await _pump(tester);
      screen = ScreenHarness(tester);
      await screen.byKey(ButtonHarness.kind, const Key('a-dialog')).tap();
      await screen.keys.typeAtCaret('ab', settle: false);
      router.go('/b');
      await tester.pump(const Duration(milliseconds: 50));
      expect(pages().keeping, isTrue);
      await screen.keys.escape();
      await tester.pumpAndSettle();
      expect(pages().keeping, isFalse);
      expect(pages().pagesHaveFocus, isTrue);
    },
  );

  testWidgets(
    'a page came under a dialog while the person typed in it; the dialog closes by itself within the moment (no key, no click): the keyboard goes to the new page, not nowhere',
    (tester) async {
      final router = await _pump(tester);
      screen = ScreenHarness(tester);
      await screen.byKey(ButtonHarness.kind, const Key('a-dialog')).tap();
      await screen.keys.typeAtCaret('ab', settle: false);
      router.go('/b');
      await tester.pump(const Duration(milliseconds: 50));
      expect(pages().keeping, isTrue);
      _closeDialog!();
      await tester.pumpAndSettle();
      expect(pages().keeping, isFalse);
      expect(pages().pagesHaveFocus, isTrue);
      expect(_table.hasFocus || field('b-field').hasFocus, isTrue);
    },
  );

  testWidgets(
    'typed in a dialog over the shell, Enter picks a page and closes it (as Ctrl+K does): the page takes the keyboard',
    (tester) async {
      final router = await _pump(tester);
      screen = ScreenHarness(tester);
      await screen.byKey(ButtonHarness.kind, const Key('palette-button')).tap();
      expect(field('palette-field').hasFocus, isTrue);
      await screen.keys.typeAtCaret('Б', settle: false);
      // The key Enter, then the field submits (the action of the text input).
      await screen.keys.press(LogicalKeyboardKey.enter);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(router.state.uri.path, '/b');
      expect(pages().keeping, isFalse);
      expect(pages().pagesHaveFocus, isTrue);
    },
  );

  // `_Keeper` of `typed_ahead.dart`: a page takes the focus from a field
  // outside the pages while the user is not typing (`PagesFocusScope` holds
  // nothing), and the field gets it back.
  group('the keyboard given back to a field outside the pages', () {
    Future<void> inPanel(WidgetTester tester) async {
      await _pump(tester);
      TypedWhileLoading.watch();
      screen = ScreenHarness(tester);
      await field('panel-field').tap();
      expect(field('panel-field').hasFocus, isTrue);
    }

    /// The keeper's time limit is measured by wall-clock time.
    Future<void> wait(WidgetTester tester, int milliseconds) => tester.runAsync(
      () => Future<void>.delayed(Duration(milliseconds: milliseconds)),
    );

    testWidgets('the page takes the focus again each time, at once (the '
        'browser gives it the focus of the view): the tug ends within the '
        'frame, the window does not hang, and a click into the field takes '
        'the keyboard', (tester) async {
      await inPanel(tester);
      final taken = await pages().pageTakesFocusEachTime(
        const Key('a-field'),
        () async {
          pages().pageTakesFocus(const Key('a-field'));
          await tester.pump();
        },
      );
      expect(taken, lessThan(10));
      await tester.pumpAndSettle();
      await field('panel-field').tap();
      await screen.keys.typeAtCaret('12');
      expect(field('panel-field').text, '12');
      expect(field('panel-field').hasFocus, isTrue);
    });

    testWidgets('the page takes the focus again after every frame: the tug '
        'ends in a second', (tester) async {
      await inPanel(tester);
      var frames = 0;
      final taken = await pages().pageTakesFocusEachTime(
        const Key('a-field'),
        () async {
          pages().pageTakesFocus(const Key('a-field'));
          for (; frames < 40; frames++) {
            await tester.pump(const Duration(milliseconds: 50));
            await wait(tester, 50);
          }
        },
        afterFrame: true,
      );
      expect(taken, greaterThan(1));
      expect(taken, lessThan(frames - 10));
      expect(pages().pagesHaveFocus, isTrue);
    });

    testWidgets('a page that takes the focus a few times within the second, '
        'and one that comes later: the field has the keyboard after each, its '
        'caret and every character typed between', (tester) async {
      await inPanel(tester);
      Future<void> taken() async {
        pages().pageTakesFocus(const Key('a-field'));
        await tester.pump();
        await tester.pump();
        expect(field('panel-field').hasFocus, isTrue);
      }

      await screen.keys.typeAtCaret('1', settle: false);
      await taken();
      await screen.keys.typeAtCaret('2', settle: false);
      await taken();
      await screen.keys.typeAtCaret('3', settle: false);
      await taken();
      await screen.keys.typeAtCaret('4', settle: false);
      await wait(tester, 1100);
      await taken();
      await screen.keys.typeAtCaret('5', settle: false);
      await wait(tester, 1100);
      await taken();
      await screen.keys.typeAtCaret('6', settle: false);
      await tester.pumpAndSettle();
      expect(field('panel-field').text, '123456');
      expect(field('panel-field').hasFocus, isTrue);
    });
  });
}
