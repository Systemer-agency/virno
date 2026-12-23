import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

/// After a save the list shows the row the user came back to: it glides into
/// view and carries the «just changed» mark for a moment. A reload announces
/// itself with a quiet line. A cursor that jumps more than a row glides; a step
/// of one row does not.

List<String> _names(int n) => [
  for (var i = 0; i < n; i++) 'Рядок ${i.toString().padLeft(3, '0')}',
];

class _Rig {
  _Rig(this.rows, this.reloading, this.navigator);

  final ValueNotifier<List<String>> rows;
  final ValueNotifier<bool> reloading;
  final GlobalKey<NavigatorState> navigator;
}

Future<(_Rig, DenseTableHarness)> _pump(
  WidgetTester tester, {
  int count = 100,
  bool reduced = false,
}) async {
  tester.view.physicalSize = const Size(1000, 600);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final rig = _Rig(
    ValueNotifier(_names(count)),
    ValueNotifier(false),
    GlobalKey<NavigatorState>(),
  );
  addTearDown(rig.rows.dispose);
  addTearDown(rig.reloading.dispose);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      navigatorKey: rig.navigator,
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(disableAnimations: reduced),
        child: child!,
      ),
      home: Scaffold(
        body: ListenableBuilder(
          listenable: Listenable.merge([rig.rows, rig.reloading]),
          builder: (context, _) => DenseTable<String>(
            key: const Key('grid'),
            rows: rig.rows.value,
            rowKey: (r) => r,
            autofocus: true,
            reloading: rig.reloading.value,
            onActivate: (_, _) {},
            columns: [GridColumn(id: 'name', label: 'Назва', value: (r) => r)],
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  final table = ScreenHarness(tester)
      .byKey(DenseTableHarness.kind, const Key('grid'));
  return (rig, table);
}

/// The distance in px from the middle of the row at [position] to the middle of
/// the rows of [table] (below its header).
double _offMiddle(DenseTableHarness table, int position) {
  final rows = table.rect;
  final middle = (rows.top + DsGrid.headerHeight + rows.bottom) / 2;
  return (table.row(position).rect.center.dy - middle).abs();
}

/// Whether the row at [position] is wholly in the visible rows of [table]
/// (built is not enough: the list builds rows beyond its edges).
bool _inView(DenseTableHarness table, int position) {
  final row = table.row(position);
  if (!row.exists) return false;
  final rows = table.rect;
  final r = row.rect;
  return r.top >= rows.top + DsGrid.headerHeight - 0.5 &&
      r.bottom <= rows.bottom + 0.5;
}

void main() {
  group('reveal: the row the person came back to', () {
    testWidgets('glides into the middle of the view and is marked: the mark '
        'comes at once, holds and fades slowly', (tester) async {
      final (_, table) = await _pump(tester);
      final plain = table.row(0).fill;

      await table.reveal(80);
      expect(table.selectedIndex, 80);
      // midway: the rows are on their way, not there yet
      await tester.pump(const Duration(milliseconds: 150));
      final midway = table.verticalOffset;
      expect(midway, greaterThan(0));
      await tester.pump(DsDuration.scroll);
      expect(table.verticalOffset, greaterThan(midway));
      expect(_offMiddle(table, 80), lessThanOrEqualTo(DsGrid.rowHeight));

      // The mark is at its peak and is on the row.
      expect(table.markedPositions, [80]);
      expect(table.markLevel, 1);
      final marked = table.row(80).fill;
      expect(marked, isNot(plain));
      expect(table.row(80).markColor, isNotNull);

      // It holds…
      await tester.pump(const Duration(milliseconds: 1000));
      expect(table.markLevel, 1);
      // …then fades slowly: midway it is fainter, not gone
      await tester.pump(const Duration(milliseconds: 400));
      expect(table.markLevel, inExclusiveRange(0, 1));
      final fading = table.row(80).fill;
      expect(fading, isNot(marked));

      await tester.pump(DsDuration.highlightFade);
      await tester.pump();
      expect(table.markedPositions, isEmpty);
      expect(table.markLevel, 0);
      // Back to the plain selection: the fill of the selected row.
      await table.reveal(0, mark: false);
      await tester.pumpAndSettle();
      expect(table.row(0).fill, plain);
    });

    testWidgets('with «less motion» the row is in view at once and the mark '
        'comes and goes without a fade', (tester) async {
      final (_, table) = await _pump(tester, reduced: true);
      await table.reveal(80);
      // No glide: there after one frame.
      expect(_offMiddle(table, 80), lessThanOrEqualTo(DsGrid.rowHeight));
      expect(table.markLevel, 1);
      await tester.pump(
        DsDuration.highlightHold - const Duration(milliseconds: 50),
      );
      expect(table.markLevel, 1);
      await tester.pump(const Duration(milliseconds: 100));
      expect(table.markLevel, 0);
      expect(table.markedPositions, isEmpty);
    });

    testWidgets('a row in view stays where it is; mark: false — the cursor '
        'without the mark', (tester) async {
      final (_, table) = await _pump(tester);
      await table.reveal(3);
      await tester.pump(const Duration(milliseconds: 500));
      expect(table.verticalOffset, 0);
      expect(table.markedPositions, [3]);
      await tester.pumpAndSettle();

      await table.reveal(5, mark: false);
      await tester.pumpAndSettle();
      expect(table.selectedIndex, 5);
      expect(table.markedPositions, isEmpty);
    });

    testWidgets('the mark follows the row, not its place, when the rows come '
        'anew in another order', (tester) async {
      final (rig, table) = await _pump(tester, count: 10);
      await table.reveal(2);
      await tester.pump(const Duration(milliseconds: 200));
      expect(table.markedPositions, [2]);
      rig.rows.value = rig.rows.value.reversed.toList();
      await tester.pump();
      expect(table.markedPositions, [7]);
      expect(table.row(7).cellTexts, ['Рядок 002']);
      await tester.pumpAndSettle();
      expect(table.markedPositions, isEmpty);
    });

    testWidgets('waits while the page above it goes away: the eye sees the '
        'row light, not the end of it behind the form', (tester) async {
      final (rig, table) = await _pump(tester);
      unawaited(
        rig.navigator.currentState!.push(
          MaterialPageRoute<void>(
            builder: (_) => const Scaffold(body: Text('Форма')),
          ),
        ),
      );
      await tester.pumpAndSettle();
      rig.navigator.currentState!.pop();
      await tester.pump();
      // The form is going away: the cursor is on the row already, while the
      // glide and the mark wait for the page.
      await table.reveal(80);
      expect(table.selectedIndex, 80);
      expect(table.markedPositions, isEmpty);
      expect(table.verticalOffset, 0);
      await tester.pump(const Duration(milliseconds: 100));
      expect(table.markedPositions, isEmpty);
      await tester.pump(const Duration(milliseconds: 600));
      expect(table.markedPositions, [80]);
      await tester.pumpAndSettle();
      expect(_offMiddle(table, 80), lessThanOrEqualTo(DsGrid.rowHeight));
    });
  });

  group('the cursor of the keys', () {
    testWidgets('a step of one row follows the key at once; PgDn glides', (
      tester,
    ) async {
      final (_, table) = await _pump(tester);
      HarnessSettle.oneFrame();
      final keys = ScreenHarness(tester).keys;
      // Goes down past the last row in view: from then on each ↓ immediately
      // moves the rows by one row.
      var guard = 0;
      while (table.verticalOffset == 0 && guard++ < 40) {
        await keys.arrowDown();
      }
      final first = table.verticalOffset;
      expect(first, inInclusiveRange(1, DsGrid.rowHeight));
      await keys.arrowDown();
      expect(table.verticalOffset, first + DsGrid.rowHeight);

      final before = table.verticalOffset;
      await keys.pageDown();
      final midway = table.verticalOffset;
      expect(midway, lessThan(before + DsGrid.rowHeight * 2));
      await tester.pump(DsDuration.scroll);
      await tester.pump();
      expect(table.verticalOffset, greaterThan(before + DsGrid.rowHeight * 2));
      // The selected row is in view at the end of the glide.
      expect(table.row(table.selectedPosition).exists, isTrue);
    });

    testWidgets('PgDn pressed again while the rows glide counts from where '
        'they go, not from the middle of the way', (tester) async {
      final (_, table) = await _pump(tester);
      HarnessSettle.oneFrame();
      final keys = ScreenHarness(tester).keys;
      await keys.pageDown();
      await keys.pageDown();
      await keys.pageDown();
      await tester.pump(DsDuration.scroll);
      await tester.pump();
      final settled = table.verticalOffset;
      // Presses the same three pages with the rows at rest in between.
      final (_, again) = await _pump(tester);
      HarnessSettle.reset();
      final keys2 = ScreenHarness(tester).keys;
      await keys2.pageDown();
      await keys2.pageDown();
      await keys2.pageDown();
      expect(again.selectedIndex, table.selectedIndex);
      expect(again.verticalOffset, settled);
    });

    testWidgets('a held key follows the key: its repeats go at once, the '
        'cursor stays in view and nothing is left to glide on release', (
      tester,
    ) async {
      final (_, table) = await _pump(tester, count: 2000);
      HarnessSettle.oneFrame();
      final keys = ScreenHarness(tester).keys;
      final pgDn = LogicalKeyboardKey.pageDown;
      // The first press glides; the system's key repeats arrive every 33 ms
      // after its delay.
      await keys.down(pgDn);
      await tester.pump(const Duration(milliseconds: 500));
      for (var i = 0; i < 30; i++) {
        await keys.repeat(pgDn);
        await tester.pump(const Duration(milliseconds: 33));
        expect(
          _inView(table, table.selectedPosition),
          isTrue,
          reason: 'repeat $i: the cursor row is out of view',
        );
      }
      await keys.up(pgDn);
      final released = table.verticalOffset;
      await tester.pump(DsDuration.scroll);
      expect(table.verticalOffset, released);

      // ← → of a wide table follow the same rule in the same branch
      // (`_scrollHorizontally`), and so does ↓ held right after a PgDn glide.
      await keys.pageDown();
      await keys.down(LogicalKeyboardKey.arrowDown);
      for (var i = 0; i < 40; i++) {
        await keys.repeat(LogicalKeyboardKey.arrowDown);
        await tester.pump(const Duration(milliseconds: 33));
      }
      await keys.up(LogicalKeyboardKey.arrowDown);
      expect(_inView(table, table.selectedPosition), isTrue);
    });

    testWidgets('with «less motion» PgDn is there at once', (tester) async {
      final (_, table) = await _pump(tester, reduced: true);
      HarnessSettle.oneFrame();
      // The first page stays in view; the second scrolls.
      await ScreenHarness(tester).keys.pageDown();
      await ScreenHarness(tester).keys.pageDown();
      final once = table.verticalOffset;
      expect(once, greaterThan(0));
      await tester.pump(DsDuration.scroll);
      expect(table.verticalOffset, once);
    });

    testWidgets('a selection put back by the program is there at once', (
      tester,
    ) async {
      final (_, table) = await _pump(tester);
      table.stateAs<DenseTableState<String>>().select(80);
      await tester.pump();
      final once = table.verticalOffset;
      expect(once, greaterThan(0));
      await tester.pump(DsDuration.scroll);
      expect(table.verticalOffset, once);
      expect(table.markedPositions, isEmpty);
    });
  });

  group('a reload', () {
    testWidgets('a quiet line under the header that takes no room and comes '
        'in softly', (tester) async {
      final (rig, table) = await _pump(tester);
      final row = table.row(0).rect;
      expect(table.reloading, isFalse);

      rig.reloading.value = true;
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 60));
      expect(table.reloading, isTrue);
      expect(table.reloadLineOpacity, inExclusiveRange(0, 1));
      await tester.pump(DsDuration.dataIn);
      expect(table.reloadLineOpacity, 1);
      expect(table.row(0).rect, row);

      rig.reloading.value = false;
      await tester.pumpAndSettle();
      expect(table.reloading, isFalse);
      expect(table.reloadLineOpacity, 0);
      expect(table.row(0).rect, row);
    });

    testWidgets('with «less motion» the line is there at once', (tester) async {
      final (rig, table) = await _pump(tester, reduced: true);
      rig.reloading.value = true;
      await tester.pump();
      await tester.pump();
      expect(table.reloadLineOpacity, 1);
      rig.reloading.value = false;
      await tester.pumpAndSettle();
      expect(table.reloadLineOpacity, 0);
    });

    testWidgets('over the cards: along the bottom of their bar', (
      tester,
    ) async {
      GridLayoutChoice.debugForced = GridLayout.cards;
      addTearDown(() => GridLayoutChoice.debugForced = null);
      final (rig, table) = await _pump(tester, count: 5);
      expect(table.showsCards, isTrue);
      rig.reloading.value = true;
      await tester.pump();
      await tester.pump(DsDuration.dataIn);
      expect(table.reloading, isTrue);
      expect(table.reloadLineOpacity, 1);
      rig.reloading.value = false;
      await tester.pumpAndSettle();
      await table.reveal(3);
      await tester.pump(const Duration(milliseconds: 300));
      expect(table.row(3).markColor, isNotNull);
      await tester.pumpAndSettle();
      expect(table.row(3).markColor, isNull);
    });
  });
}
