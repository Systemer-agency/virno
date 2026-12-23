// The keys typed while a page loads (`TypedWhileLoading`,
// core/ui/typed_ahead.dart): where they go, and where they never go. The forms
// themselves: document_typed_while_loading_ test.dart and
// catalog_item_typed_while_loading_test.dart.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;
import 'package:oblik/core/ui/async_view/async_view.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';

/// What the page shows once it has loaded.
enum _Then { field, secret, checkbox, nothing, focused }

/// A text field that the page focuses itself after its first frame (as a page
/// that keeps the keyboard does), regardless of what had the focus before.
class _FocusedLater extends StatefulWidget {
  const _FocusedLater();

  @override
  State<_FocusedLater> createState() => _FocusedLaterState();
}

class _FocusedLaterState extends State<_FocusedLater> {
  final _focus = FocusNode();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _focus.requestFocus());
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      TextField(key: const Key('field'), focusNode: _focus);
}

/// A page that loads while [loading] is true, then shows what [then] returns;
/// [aside] is a text field of the page next to the spinner (a panel loads while
/// the user types in a field of the page).
class _Page extends StatelessWidget {
  const _Page({required this.loading, required this.then, this.aside = false});

  final ValueNotifier<bool> loading;
  final _Then then;
  final bool aside;

  @override
  Widget build(BuildContext context) => Scaffold(
    body: Column(
      children: [
        if (aside) const _Grid(),
        Expanded(
          child: ValueListenableBuilder(
            valueListenable: loading,
            builder: (_, busy, _) => busy
                ? const LoadingIndicator(label: 'Відкриття…')
                : switch (then) {
                    _Then.field => const TextField(
                      key: Key('field'),
                      autofocus: true,
                    ),
                    _Then.secret => const TextField(
                      key: Key('field'),
                      autofocus: true,
                      obscureText: true,
                    ),
                    _Then.checkbox => Column(
                      children: [
                        Checkbox(
                          autofocus: true,
                          value: false,
                          onChanged: (_) {},
                        ),
                        const TextField(key: Key('field')),
                      ],
                    ),
                    _Then.nothing => const TextField(key: Key('field')),
                    _Then.focused => const _FocusedLater(),
                  },
          ),
        ),
      ],
    ),
  );
}

/// A part of the page that takes the keys itself, as a grid does (for its
/// search by the typed letters); it shows what it got.
class _Grid extends StatefulWidget {
  const _Grid();

  @override
  State<_Grid> createState() => _GridState();
}

class _GridState extends State<_Grid> {
  String _got = '';

  @override
  Widget build(BuildContext context) => Focus(
    autofocus: true,
    onKeyEvent: (_, event) {
      final ch = event.character;
      if (event is KeyDownEvent && ch != null) {
        setState(() => _got += ch);
        return KeyEventResult.handled;
      }
      return KeyEventResult.ignored;
    },
    child: Text('сітка: $_got', key: const Key('grid')),
  );
}

Future<(ScreenHarness, ValueNotifier<bool>)> _pump(
  WidgetTester tester,
  _Then then, {
  bool aside = false,
}) async {
  final loading = ValueNotifier(true);
  addTearDown(loading.dispose);
  await tester.pumpWidget(
    MaterialApp(
      home: _Page(loading: loading, then: then, aside: aside),
    ),
  );
  // Watches as every client startup does (`clientApp`).
  TypedWhileLoading.watch();
  HarnessSettle.framesOnly();
  await tester.pump();
  return (ScreenHarness(tester), loading);
}

Future<void> _loaded(ScreenHarness screen, ValueNotifier<bool> loading) async {
  loading.value = false;
  HarnessSettle.reset();
  await screen.settle();
}

TextFieldHarness _field(ScreenHarness screen, String key) =>
    screen.byKey(TextFieldHarness.kind, Key(key));

void main() {
  testWidgets('the field the page focuses itself gets what was typed', (
    tester,
  ) async {
    final (screen, loading) = await _pump(tester, _Then.field);
    await screen.keys.typeKeys('Бета 15');
    await _loaded(screen, loading);
    expect(_field(screen, 'field').hasFocus, isTrue);
    expect(_field(screen, 'field').text, 'Бета 15');
  });

  testWidgets('a field that hides what is typed never gets it (Н13)', (
    tester,
  ) async {
    final (screen, loading) = await _pump(tester, _Then.secret);
    await screen.keys.typeKeys('secret');
    await _loaded(screen, loading);
    expect(_field(screen, 'field').hasFocus, isTrue);
    expect(_field(screen, 'field').text, '');
  });

  testWidgets('the first focus is not a text field: the typed is dropped, a '
      'field chosen later gets none of it', (tester) async {
    final (screen, loading) = await _pump(tester, _Then.checkbox);
    await screen.keys.typeKeys('15');
    await _loaded(screen, loading);
    await _field(screen, 'field').focus();
    expect(_field(screen, 'field').text, '');
  });

  testWidgets('the page focuses no field: the typed is dropped after a '
      'while', (tester) async {
    final (screen, loading) = await _pump(tester, _Then.nothing);
    await screen.keys.typeKeys('15');
    await _loaded(screen, loading);
    await tester.pump(const Duration(seconds: 2));
    await _field(screen, 'field').focus();
    expect(_field(screen, 'field').text, '');
  });

  testWidgets('a part of the page holds the keyboard while another part '
      'loads: the keys go there, nothing is held back', (tester) async {
    final (screen, loading) = await _pump(tester, _Then.focused, aside: true);
    await screen.keys.typeKeys('аб');
    expect(screen, showsText('сітка: аб'));
    await _loaded(screen, loading);
    // The page then focuses its field itself: none of it is there.
    expect(_field(screen, 'field').hasFocus, isTrue);
    expect(_field(screen, 'field').text, '');
  });

  testWidgets('a click while loading: the typed is the person\'s to type '
      'again where they clicked', (tester) async {
    final (screen, loading) = await _pump(tester, _Then.field);
    await screen.keys.typeKeys('15');
    await screen.first(LoadingHarness.kind).tap();
    await _loaded(screen, loading);
    expect(_field(screen, 'field').text, '');
  });

  testWidgets('Esc while loading drops the typed and goes on to the page', (
    tester,
  ) async {
    final (screen, loading) = await _pump(tester, _Then.field);
    await screen.keys.typeKeys('15');
    await screen.keys.press(LogicalKeyboardKey.escape);
    await _loaded(screen, loading);
    expect(_field(screen, 'field').text, '');
  });

  // The loading spinner appears only past `DsDuration.loadingDelay`. The keys
  // are held from the first frame whether it appears or not, and the data
  // arrive immediately: the field holds the typed text in the frame it is
  // built.
  for (final (name, wait) in [
    (
      'before the threshold: no spinner is ever seen',
      const Duration(milliseconds: 50),
    ),
    (
      'past the threshold: the spinner is seen first',
      const Duration(seconds: 1),
    ),
  ]) {
    testWidgets('the data come $name, the field gets the typed at once', (
      tester,
    ) async {
      final loading = ValueNotifier(true);
      addTearDown(loading.dispose);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ValueListenableBuilder(
              valueListenable: loading,
              builder: (_, busy, _) => DsDataSwitcher(
                state: busy,
                child: busy
                    ? const LoadingIndicator()
                    : const TextField(key: Key('field'), autofocus: true),
              ),
            ),
          ),
        ),
      );
      TypedWhileLoading.watch();
      // The keys take no time themselves: the test does the waiting.
      HarnessSettle.oneFrame();
      await tester.pump();
      final screen = ScreenHarness(tester);
      await screen.keys.typeKeys('15');
      await tester.pump(wait);
      expect(
        screen.first(DsLoadingDelayHarness.kind).isShown,
        wait >= DsDuration.loadingDelay,
      );
      loading.value = false;
      await tester.pump();
      await tester.pump();
      expect(screen.has(LoadingHarness.kind), isFalse);
      expect(_field(screen, 'field').text, '15');
      expect(_field(screen, 'field').hasFocus, isTrue);
      HarnessSettle.reset();
    });
  }

  // A command waits for the server, then opens a card and awaits it until it
  // closes (Створити, F9, Enter on a catalog list: `pushPage`). The keys held
  // while it runs belong to the card once its spinner is there: they are not
  // kept until the command is done and then given to the list under the card.
  testWidgets('a command opens a page after the server, and awaits it: what '
      'was typed meanwhile goes into the field of that page, nothing into '
      'the list', (tester) async {
    final server = Completer<void>();
    final loading = ValueNotifier(true);
    addTearDown(loading.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Column(
            children: [
              const _Grid(),
              Builder(
                builder: (context) => FilledButton(
                  key: const Key('create'),
                  onPressed: () {
                    // What `ActionHost.run` does for its command.
                    final done = Completer<void>();
                    TypedWhileLoading.openingWhile(done.future);
                    unawaited(() async {
                      await server.future;
                      if (!context.mounted) return;
                      await Navigator.of(context).push(
                        MaterialPageRoute<void>(
                          builder: (_) => Scaffold(
                            body: _Page(loading: loading, then: _Then.field),
                          ),
                        ),
                      );
                      done.complete();
                    }());
                  },
                  child: const Text('Створити'),
                ),
              ),
            ],
          ),
        ),
      ),
    );
    TypedWhileLoading.watch();
    await tester.pump();
    final screen = ScreenHarness(tester);
    await screen.byKey(ButtonHarness.kind, const Key('create')).tap();
    await screen.keys.typeKeys('Альфа');
    // The server answers some frames later; the card loads.
    await tester.pump();
    await tester.pump();
    server.complete();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await _loaded(screen, loading);
    expect(_field(screen, 'field').hasFocus, isTrue);
    expect(_field(screen, 'field').text, 'Альфа');
  });
}
