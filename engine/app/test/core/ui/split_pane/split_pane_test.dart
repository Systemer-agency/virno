// SplitPane: drag, minimums, collapse by a double click, restoring the share
// from KeyValueStore / ui.prefs.
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/tokens/ds_tokens.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/core/ui/split_pane/split_pane.dart';
import 'package:oblik/core/ui_prefs.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../ds/gallery_harness.dart';

const _first = Key('first');
const _second = Key('second');
const _header = Key('header');

/// What a test set up: the fake server, the browser cache, the providers.
class _Setup {
  _Setup(this.rpc, this.store, this.container);
  final FakeRpc rpc;
  final MemoryKeyValueStore store;
  final ProviderContainer container;
}

Future<_Setup> _pump(
  WidgetTester tester, {
  Size size = const Size(1000, 700),
  Map<String, String> store = const {},
  double initialSecond = 0.30,
  double minFirst = 200,
  double minSecond = 96,
  bool withHeader = true,
  Axis axis = Axis.vertical,
  bool? collapsed,
  ValueChanged<bool>? onCollapsedChanged,
  String id = 'docForm.bottom',
  bool reduced = false,
}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  final rpc = FakeRpc()..onValue('ui.prefs.set', {'ok': true});
  final kv = MemoryKeyValueStore(store);
  final container = ProviderContainer(
    overrides: [
      rpcProvider.overrideWithValue(rpc),
      keyValueStoreProvider.overrideWithValue(kv),
    ],
  );
  addTearDown(container.dispose);
  await tester.pumpWidget(
    UncontrolledProviderScope(
      container: container,
      child: MaterialApp(
        theme: AppTheme.of(),
        // «Reduce motion» of the system.
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context).copyWith(disableAnimations: reduced),
          child: child!,
        ),
        home: Scaffold(
          body: SplitPane(
            id: id,
            axis: axis,
            initialSecond: initialSecond,
            minFirst: minFirst,
            minSecond: minSecond,
            collapsed: collapsed,
            onCollapsedChanged: onCollapsedChanged,
            secondHeader: withHeader
                ? const SizedBox(
                    key: _header,
                    height: 32,
                    child: Text('Дт/Кт (2)'),
                  )
                : null,
            first: const ColoredBox(key: _first, color: Colors.white),
            second: const ColoredBox(key: _second, color: Colors.grey),
          ),
        ),
      ),
    ),
  );
  await tester.pump();
  return _Setup(rpc, kv, container);
}

/// [_pump] under the scope of the input mode, as in the app: a finger
/// switches it to touch.
Future<void> _pumpWithMode(WidgetTester tester) async {
  tester.view.physicalSize = const Size(1000, 700);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  final rpc = FakeRpc()..onValue('ui.prefs.set', {'ok': true});
  final container = ProviderContainer(
    overrides: [
      rpcProvider.overrideWithValue(rpc),
      keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore({})),
    ],
  );
  addTearDown(container.dispose);
  await tester.pumpWidget(
    UncontrolledProviderScope(
      container: container,
      child: MaterialApp(
        theme: AppTheme.of(),
        home: const InputModeScope(
          child: Scaffold(
            body: SplitPane(
              id: 'docForm.bottom',
              minFirst: 200,
              first: ColoredBox(key: _first, color: Colors.white),
              second: ColoredBox(key: _second, color: Colors.grey),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pump();
}

/// The test's own pane or header [key].
WidgetHarness _box(WidgetTester tester, Key key) =>
    ScreenHarness(tester).box(key);

double _h(WidgetTester tester, Key key) => _box(tester, key).size.height;

SplitPaneHarness _pane(WidgetTester tester) =>
    ScreenHarness(tester).first(SplitPaneHarness.kind);

void main() {
  testWidgets('initial share, header above the second pane', (tester) async {
    await _pump(tester);
    // 700 − 6 (divider) = 694; second = 0.30 · 694 = 208.2 incl. header.
    expect(_h(tester, _first), closeTo(694 - 208.2, 0.5));
    expect(_h(tester, _second), closeTo(208.2 - 32, 0.5));
    expect(ScreenHarness(tester), showsText('Дт/Кт (2)'));
  });

  testWidgets('dragging changes the heights and is stored on release', (
    tester,
  ) async {
    final h = await _pump(tester);
    final before = _h(tester, _first);
    await _pane(tester).dragDivider(const Offset(0, -100));
    expect(_h(tester, _first), closeTo(before - 100, 2));
    final saved = h.rpc.lastParams('ui.prefs.set')['values']! as Map;
    final value = saved['split.docForm.bottom'] as Map;
    expect(value['c'], false);
    expect((value['f'] as num).toDouble(), closeTo((208.2 + 100) / 694, 0.005));
    expect(h.store.getString('ui.pref.split.docForm.bottom'), isNotNull);
  });

  testWidgets('minimums: the first pane never goes below minFirst', (
    tester,
  ) async {
    await _pump(tester);
    await _pane(tester).dragDivider(const Offset(0, -600));
    expect(_h(tester, _first), closeTo(200, 0.5));
    // And the second pane not below minSecond (without collapsing when the
    // drag stops above half of it).
    await _pane(tester).dragDivider(const Offset(0, 420));
    expect(_h(tester, _second) + 32, closeTo(96, 0.5));
  });

  testWidgets('double click collapses to the header and expands back', (
    tester,
  ) async {
    final h = await _pump(tester);
    await _pane(tester).toggle();
    expect(_box(tester, _second), isNotShown);
    expect(ScreenHarness(tester), showsText('Дт/Кт (2)')); // header stays
    expect(_h(tester, _first), closeTo(700 - 6 - 32, 0.5));
    final saved = h.rpc.lastParams('ui.prefs.set')['values']! as Map;
    expect((saved['split.docForm.bottom'] as Map)['c'], true);

    await _pane(tester).toggle();
    expect(_box(tester, _second), isShown);
    expect(_h(tester, _first), closeTo(694 - 208.2, 0.5));
  });

  testWidgets('dragging to the bottom collapses', (tester) async {
    await _pump(tester);
    await _pane(tester).dragDivider(const Offset(0, 300));
    expect(_box(tester, _second), isNotShown);
  });

  testWidgets('the share is restored from the browser cache (after F5)', (
    tester,
  ) async {
    await _pump(
      tester,
      store: {
        'ui.pref.split.docForm.bottom': jsonEncode({'f': 0.5, 'c': false}),
      },
    );
    expect(_h(tester, _first), closeTo(347, 0.5));
  });

  testWidgets('a collapsed state is restored', (tester) async {
    await _pump(
      tester,
      store: {
        'ui.pref.split.docForm.bottom': jsonEncode({'f': 0.5, 'c': true}),
      },
    );
    expect(_box(tester, _second), isNotShown);
    expect(ScreenHarness(tester), showsText('Дт/Кт (2)'));
  });

  testWidgets('a value loaded from the base later moves the divider', (
    tester,
  ) async {
    final h = await _pump(tester);
    h.container.read(layoutPrefsProvider.notifier).restore({
      'split.docForm.bottom': {'f': 0.5, 'c': false},
      'workingPeriod': '2025-12',
    });
    await tester.pump();
    expect(_h(tester, _first), closeTo(347, 0.5));
    // Restored values are not written back to the server.
    expect(h.rpc.count('ui.prefs.set'), 0);
    expect(
      h.container.read(layoutPrefsProvider).containsKey('workingPeriod'),
      isFalse,
    );
  });

  testWidgets('the share survives a window resize (stored as a fraction)', (
    tester,
  ) async {
    await _pump(
      tester,
      store: {
        'ui.pref.split.docForm.bottom': jsonEncode({'f': 0.5, 'c': false}),
      },
    );
    tester.view.physicalSize = const Size(1000, 1006);
    await tester.pump();
    expect(_h(tester, _first), closeTo(500, 0.5));
  });

  testWidgets('a too small window collapses the second pane automatically', (
    tester,
  ) async {
    final h = await _pump(tester, size: const Size(800, 250));
    expect(_box(tester, _second), isNotShown);
    expect(ScreenHarness(tester), showsText('Дт/Кт (2)'));
    expect(h.rpc.count('ui.prefs.set'), 0); // not stored
  });

  testWidgets('keyboard on the focused divider: ↑ grows, Enter collapses', (
    tester,
  ) async {
    await _pump(tester);
    final pane = _pane(tester);
    await pane.focusDivider();
    await tester.pump(const Duration(milliseconds: 400));
    final before = _h(tester, _second);
    await pane.keys.send(LogicalKeyboardKey.arrowUp);
    await tester.pump();
    expect(_h(tester, _second), closeTo(before + 0.05 * 694, 0.5));
    await pane.keys.send(LogicalKeyboardKey.enter);
    // The pane folds smoothly, then it is gone.
    await tester.pump();
    await tester.pump(DsDuration.collapse * 2);
    await tester.pump();
    expect(_box(tester, _second), isNotShown);
    await pane.keys.send(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(_box(tester, _second), isShown);
  });

  testWidgets('controlled collapsed: reports and follows the owner', (
    tester,
  ) async {
    final reported = <bool>[];
    await _pump(tester, collapsed: false, onCollapsedChanged: reported.add);
    await _pane(tester).toggle();
    expect(reported, [true]);
    // The owner has not changed `collapsed` yet: still expanded.
    expect(_box(tester, _second), isShown);
  });

  testWidgets('controlled collapsed: a change by the owner is applied and '
      'stored without touching providers during build', (tester) async {
    final rpc = FakeRpc()..onValue('ui.prefs.set', {'ok': true});
    final kv = MemoryKeyValueStore();
    var collapsed = false;
    late StateSetter setOuter;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          rpcProvider.overrideWithValue(rpc),
          keyValueStoreProvider.overrideWithValue(kv),
        ],
        child: MaterialApp(
          theme: AppTheme.of(),
          home: Scaffold(
            body: StatefulBuilder(
              builder: (context, setState) {
                setOuter = setState;
                return SplitPane(
                  id: 'docForm.bottom',
                  collapsed: collapsed,
                  onCollapsedChanged: (v) => setState(() => collapsed = v),
                  secondHeader: const SizedBox(key: _header, height: 32),
                  first: const ColoredBox(key: _first, color: Colors.white),
                  second: const ColoredBox(key: _second, color: Colors.grey),
                );
              },
            ),
          ),
        ),
      ),
    );
    setOuter(() => collapsed = true);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(_box(tester, _second), isNotShown);
    final saved = rpc.lastParams('ui.prefs.set')['values']! as Map;
    expect((saved['split.docForm.bottom'] as Map)['c'], true);

    // The user's double click goes through the owner.
    await _pane(tester).toggle();
    expect(collapsed, isFalse);
    expect(_box(tester, _second), isShown);
  });

  testWidgets('horizontal axis splits the width', (tester) async {
    await _pump(
      tester,
      axis: Axis.horizontal,
      id: 'closing.diag',
      withHeader: false,
      initialSecond: 0.4,
      minFirst: 300,
      minSecond: 200,
    );
    final pane = _pane(tester);
    expect(pane.id, 'closing.diag');
    final w = _box(tester, _first).size.width;
    expect(w, closeTo((1000 - 6) * 0.6, 0.5));
    await pane.dragDivider(const Offset(100, 0));
    expect(_box(tester, _first).size.width, closeTo(w + 100, 2));
  });

  group('a finger and a phone', () {
    // Beside the 6 px line, within the band a finger grabs.
    const beside = Offset(
      0,
      -(SplitPane.dividerSize / 2 + SplitPane.touchSlop - 1),
    );

    testWidgets('a finger drags the divider by a band beside its line; the '
        'mouse keeps the line', (tester) async {
      await _pumpWithMode(tester);
      final pane = _pane(tester);
      final before = _h(tester, _first);
      await pane.dragWithMouse(const Offset(0, -100), beside: beside);
      expect(_h(tester, _first), closeTo(before, 0.5));

      await pane.divider.touch();
      await pane.dragWithFinger(const Offset(0, -100), beside: beside);
      expect(_h(tester, _first), closeTo(before - 100, 2));
    });

    testWidgets('a phone: panes side by side stand one under the other', (
      tester,
    ) async {
      await _pump(
        tester,
        size: WindowSize.phone,
        axis: Axis.horizontal,
        id: 'closing.diag',
        withHeader: false,
        initialSecond: 0.4,
        minFirst: 200,
        minSecond: 200,
      );
      final first = _box(tester, _first).rect;
      final second = _box(tester, _second).rect;
      expect(first.width, WindowSize.phone.width);
      expect(second.width, WindowSize.phone.width);
      expect(first.bottom, lessThanOrEqualTo(second.top));
      expect(
        second.height,
        closeTo((WindowSize.phone.height - SplitPane.dividerSize) * 0.4, 0.5),
      );
    });

    testWidgets('a tablet keeps them side by side', (tester) async {
      await _pump(
        tester,
        size: WindowSize.tablet,
        axis: Axis.horizontal,
        id: 'closing.diag',
        withHeader: false,
        initialSecond: 0.4,
        minFirst: 200,
        minSecond: 200,
      );
      final first = _box(tester, _first).rect;
      final second = _box(tester, _second).rect;
      expect(first.height, second.height);
      expect(first.right, lessThanOrEqualTo(second.left));
    });
  });

  test('SplitPrefs JSON', () {
    const p = SplitPrefs(fraction: 0.123456, collapsed: true);
    expect(p.toJson(), {'f': 0.123, 'c': true});
    expect(SplitPrefs.fromJson({'f': 2, 'c': false})!.fraction, 1.0);
    expect(SplitPrefs.fromJson('x'), isNull);
    expect(UiPrefKeys.isLayoutKey('split.x'), isTrue);
    expect(UiPrefKeys.isLayoutKey('selectedOrg'), isFalse);
  });

  group('the second pane folds and opens smoothly', () {
    // 700 − 6 = 694: open, the first pane is 694 − 208.2; folded, 694 − 32.
    const open = 694 - 208.2;
    const folded = 694.0 - 32;

    testWidgets('folding: the size moves for DsDuration.collapse, the '
        'content fades; nothing jumps', (tester) async {
      await _pump(tester);
      final pane = _pane(tester);
      HarnessSettle.oneFrame();
      await pane.toggle();
      expect(pane.isCollapsed, isTrue);
      await tester.pump(DsDuration.collapse ~/ 2);
      expect(_h(tester, _first), inExclusiveRange(open, folded));
      expect(pane.showsSecond, isTrue);
      expect(pane.secondOpacity, inExclusiveRange(0, 1));
      // The content is revealed, not squeezed: it keeps its full height.
      expect(_h(tester, _second), closeTo(208.2 - 32, 0.5));
      await tester.pump(DsDuration.collapse);
      await tester.pump();
      expect(_h(tester, _first), closeTo(folded, 0.5));
      expect(pane.showsSecond, isFalse);
    });

    testWidgets('opening: the size moves for DsDuration.expand from the '
        'header to the stored share', (tester) async {
      await _pump(
        tester,
        store: {
          'ui.pref.split.docForm.bottom': jsonEncode({'f': 0.3, 'c': true}),
        },
      );
      final pane = _pane(tester);
      expect(_h(tester, _first), closeTo(folded, 0.5));
      HarnessSettle.oneFrame();
      await pane.toggle();
      await tester.pump(DsDuration.expand ~/ 3);
      expect(_h(tester, _first), inExclusiveRange(open, folded));
      expect(pane.secondOpacity, inExclusiveRange(0, 1));
      await tester.pump(DsDuration.expand);
      expect(_h(tester, _first), closeTo(open, 0.5));
      expect(pane.secondOpacity, 1);
    });

    testWidgets('without the animations of the system it folds at once', (
      tester,
    ) async {
      await _pump(tester, reduced: true);
      final pane = _pane(tester);
      HarnessSettle.oneFrame();
      await pane.toggle();
      await tester.pump();
      expect(_h(tester, _first), closeTo(folded, 0.5));
      expect(pane.showsSecond, isFalse);
      await tester.pumpAndSettle();
    });

    testWidgets('a drag to the bottom folds at once (the pane follows the '
        'pointer)', (tester) async {
      await _pump(tester);
      final pane = _pane(tester);
      HarnessSettle.oneFrame();
      await pane.dragDivider(const Offset(0, 600));
      await tester.pump();
      expect(pane.isCollapsed, isTrue);
      expect(_h(tester, _first), closeTo(folded, 0.5));
      await tester.pumpAndSettle();
    });

    testWidgets('controlled: a drag to the bottom folds at once when the '
        'owner applies it; the owner\'s own change moves', (tester) async {
      // A drag asks the owner without animation; the owner's rebuild must not
      // turn it into an animation (the pane would lag behind the pointer).
      var collapsed = false;
      late StateSetter setOuter;
      tester.view.physicalSize = const Size(1000, 700);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            rpcProvider.overrideWithValue(
              FakeRpc()..onValue('ui.prefs.set', {'ok': true}),
            ),
            keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
          ],
          child: MaterialApp(
            theme: AppTheme.of(),
            home: Scaffold(
              body: StatefulBuilder(
                builder: (context, setState) {
                  setOuter = setState;
                  return SplitPane(
                    id: 'docForm.controlled',
                    collapsed: collapsed,
                    onCollapsedChanged: (v) => setState(() => collapsed = v),
                    secondHeader: const SizedBox(key: _header, height: 32),
                    first: const ColoredBox(key: _first, color: Colors.white),
                    second: const ColoredBox(key: _second, color: Colors.grey),
                  );
                },
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      final pane = _pane(tester);
      HarnessSettle.oneFrame();
      await pane.dragDivider(const Offset(0, 600));
      await tester.pump();
      expect(collapsed, isTrue);
      expect(_h(tester, _first), closeTo(folded, 0.5));
      expect(pane.showsSecond, isFalse);

      setOuter(() => collapsed = false);
      await tester.pump();
      await tester.pump(DsDuration.expand ~/ 3);
      final mid = _h(tester, _first);
      await tester.pumpAndSettle();
      // The share the drag left, reached smoothly.
      expect(mid, inExclusiveRange(_h(tester, _first), folded));
    });
  });
}
