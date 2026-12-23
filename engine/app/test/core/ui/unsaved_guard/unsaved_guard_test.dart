// Tests `UnsavedGuard` in a dialog: Esc closes a dialog with nothing typed
// immediately; with typed data it asks «Закрити …?» first. «Продовжити
// редагування» keeps the dialog, «Закрити без запису» discards the data and
// closes it. A dialog that wrote its data and closes itself with its result
// asks nothing. In a tab of a page (`AppTabView` builds only the shown tab),
// switching tabs asks the same question before the typed data goes.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/unsaved_guard/unsaved_guard.dart';

import '../../../harness_core/harness.dart';
import 'unsaved_guard_harness.dart';

Object? _answer;
var _discarded = 0;

Future<void> _open(WidgetTester tester) async {
  _discarded = 0;
  await tester.pumpWidget(
    const MaterialApp(home: Scaffold(body: SizedBox.expand())),
  );
  final context = ScreenHarness(tester)
      .first(WidgetHarness.ofType<Scaffold>())
      .element;
  _answer = #open;
  showAppDialog<Object>(
    context,
    builder: (_) => const _Typed(),
  ).then((v) => _answer = v).ignore();
  await tester.pumpAndSettle();
}

/// A dialog that holds typed data: «Набрати» types, «Записати» writes and
/// closes with `'saved'`.
class _Typed extends StatefulWidget {
  const _Typed();

  @override
  State<_Typed> createState() => _TypedState();
}

class _TypedState extends State<_Typed> {
  final _dirty = ValueNotifier(false);
  bool _written = false;

  @override
  void dispose() {
    _dirty.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => UnsavedGuard(
    dirty: () => !_written && _dirty.value,
    changes: _dirty,
    save: null,
    discard: () => _discarded++,
    title: 'Закрити запис?',
    message: 'Набране не записано.',
    child: AppDialog(
      title: 'Запис',
      actions: [
        TextButton(
          key: const Key('type'),
          onPressed: () => _dirty.value = true,
          child: const Text('Набрати'),
        ),
      ],
      primary: DialogPrimary.button(
        key: const Key('write'),
        onPressed: () {
          _written = true;
          Navigator.of(context).pop('saved');
        },
        label: const Text('Записати'),
      ),
      child: const SizedBox(height: 40),
    ),
  );
}

/// A page of two tabs; the first holds typed data under its guard.
Future<void> _openTabs(WidgetTester tester) async {
  _discarded = 0;
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: AppTabController(
          length: 2,
          child: Column(
            children: [
              const AppTabBar(tabs: [AppTab('Перша'), AppTab('Друга')]),
              Expanded(
                child: AppTabView(
                  children: [
                    const _TypedTab(),
                    const Text('Друга вкладка', key: Key('second')),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

/// The content of a tab that holds typed data: «Набрати» types.
class _TypedTab extends StatefulWidget {
  const _TypedTab();

  @override
  State<_TypedTab> createState() => _TypedTabState();
}

class _TypedTabState extends State<_TypedTab> {
  final _dirty = ValueNotifier(false);

  @override
  void dispose() {
    _dirty.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => UnsavedGuard(
    dirty: () => _dirty.value,
    changes: _dirty,
    save: null,
    discard: () => _discarded++,
    title: 'Закрити запис?',
    message: 'Набране не записано.',
    child: TextButton(
      key: const Key('type'),
      onPressed: () => _dirty.value = true,
      child: const Text('Набрати'),
    ),
  );
}

void main() {
  group('in a tab of a page', () {
    testWidgets('nothing typed: another tab opens at once', (tester) async {
      await _openTabs(tester);
      final screen = ScreenHarness(tester);
      await screen.first(AppTabBarHarness.kind).select('Друга');
      expect(screen.byKey(WidgetHarness.kind, const Key('second')), isShown);
    });

    testWidgets('typed: another tab asks first; «Продовжити редагування» '
        'keeps the tab, «Закрити без запису» drops the data and switches', (
      tester,
    ) async {
      await _openTabs(tester);
      final screen = ScreenHarness(tester);
      final tabs = screen.first(AppTabBarHarness.kind);
      await screen.button(const Key('type')).tap();
      await tabs.select('Друга');
      final guard = screen.first(UnsavedGuardHarness.kind);
      expect(guard.question, isShown);
      await guard.question.stay();
      expect(tabs.selectedLabel, 'Перша');
      expect(screen.button(const Key('type')), isShown);
      expect(_discarded, 0);

      // The keys of the strip ask the same.
      await tabs.next();
      expect(guard.question, isShown);
      await guard.question.discard();
      expect(_discarded, 1);
      expect(tabs.selectedLabel, 'Друга');
      expect(screen.byKey(WidgetHarness.kind, const Key('second')), isShown);
    });
  });

  testWidgets('nothing typed: Esc closes the dialog at once', (tester) async {
    await _open(tester);
    await ScreenHarness(tester).keys.escape();
    expect(_answer, isNull);
    expect(ScreenHarness(tester).dialog, isNotShown);
  });

  testWidgets('typed: Esc asks; «Продовжити редагування» keeps the dialog, '
      '«Закрити без запису» drops the data and closes it', (tester) async {
    await _open(tester);
    final screen = ScreenHarness(tester);
    await screen.button(const Key('type')).tap();
    await screen.keys.escape();
    final guard = screen.first(UnsavedGuardHarness.kind);
    expect(guard.question, isShown);
    await guard.question.stay();
    expect(_answer, #open);
    expect(_discarded, 0);

    await screen.keys.escape();
    await guard.question.discard();
    expect(_discarded, 1);
    expect(_answer, isNull);
  });

  testWidgets('a dialog that wrote its data closes itself with its result '
      'without a question', (tester) async {
    await _open(tester);
    final screen = ScreenHarness(tester);
    await screen.button(const Key('type')).tap();
    await screen.button(const Key('write')).tap();
    expect(_answer, 'saved');
  });
}
