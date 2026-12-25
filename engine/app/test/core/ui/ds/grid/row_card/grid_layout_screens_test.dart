// Tests «Таблиця / Картки» on the real screens (on a phone the table must have
// a way back to the cards). The switch is one icon button of the grid itself:
// at the right corner of the column header in the table, and at the end of the
// card bar. This holds on a phone, a tablet and the desktop, for every grid: a
// journal, a catalog list and a picker (`DenseTable`), a tabular section
// (`TableSectionGrid`). The same button switches there and back.
//
// The types are the made-up ones of the proof tests (`tasting_act`, `variety`):
// the switch knows no type by its code.
import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/form_grid/form_body.dart';
import 'package:oblik/shell/routes.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../proof/proof_fixtures.dart';
import '../../../../../support/fake_rpc.dart';
import '../../../../../support/fixtures.dart';
import '../../../../../support/test_app.dart';
import '../../../form_grid/form_grid_harness.dart';

final _acts = [
  for (final (i, (number, total)) in [
    ('АД-000007', '1440.00'),
    ('АД-000008', '980.00'),
  ].indexed)
    {
      'id': i == 0 ? actId : paymentId,
      'type': tastingType,
      'typeLabel': 'Акт дегустації',
      'number': number,
      'date': '2026-03-1${i + 4}',
      'status': 'DRAFT',
      'deletionMark': false,
      'total': total,
      r'counterparty$': '',
    },
];

FakeRpc _rpc() => proofRpc()
  ..on('doc.list', (p) => {'items': _acts, 'total': _acts.length})
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null);

const _windows = [
  ('a phone', WindowSize.phone),
  ('a tablet', WindowSize.tablet),
  ('the desktop', Size(1280, 700)),
];

/// Checks that over [table] the switch offers the other layout than the one
/// shown, and takes it there and back: with the mouse on the desktop, with a
/// finger elsewhere.
Future<void> _thereAndBack(
  DenseTableHarness Function() table, {
  required bool phone,
  required bool finger,
  required String where,
}) async {
  expect(table().showsCards, phone, reason: where);
  for (final cards in [!phone, phone]) {
    final toggle = table().layoutToggle;
    expect(toggle, isShown, reason: where);
    expect(
      toggle.tooltip,
      cards ? 'Показати картками' : 'Показати таблицею',
      reason: where,
    );
    await switch ((cards, finger)) {
      (true, true) => toggle.touchCards(),
      (true, false) => toggle.cards(),
      (false, true) => toggle.touchTable(),
      (false, false) => toggle.table(),
    };
    expect(table().showsCards, cards, reason: where);
  }
}

void main() {
  for (final (name, window) in _windows) {
    final phone = window == WindowSize.phone;
    final finger = window != _windows.last.$2;

    testWidgets('$name: a journal switches to the other layout and back', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: AppRoutes.documentJournal(),
        window: window,
      );
      await _thereAndBack(
        () => app.journal.table,
        phone: phone,
        finger: finger,
        where: '$name, журнал',
      );
    });

    testWidgets('$name: a list of a catalog switches and back', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: AppRoutes.catalog(varietyType),
        window: window,
      );
      expect(app.catalogList.table.rowCount, varieties.length);
      await _thereAndBack(
        () => app.catalogList.table,
        phone: phone,
        finger: finger,
        where: '$name, список довідника',
      );
    });

    testWidgets('$name: a picker switches and back', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: AppRoutes.document(actId),
        window: window,
      );
      await app.documentForm.field('variety').openPicker();
      await _thereAndBack(
        () => app.screen.picker.table,
        phone: phone,
        finger: finger,
        where: '$name, вікно вибору',
      );
    });

    testWidgets('$name: a tabular section switches and back; the cursor '
        'stays', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: AppRoutes.document(actId),
        window: window,
      );
      final form = app.documentForm;
      // On a phone the section lies in the scroll of the form, under the fields.
      if (phone) {
        await form.first(FormBodyHarness.kind).scrollToBox(FormBody.restKey);
      }
      final marks = form.table('marks');
      expect(marks.showsCards, phone, reason: name);
      for (final cards in [!phone, phone]) {
        final toggle = marks.layoutToggle;
        expect(toggle, isShown, reason: name);
        expect(
          toggle.tooltip,
          cards ? 'Показати картками' : 'Показати таблицею',
          reason: name,
        );
        await switch ((cards, finger)) {
          (true, true) => toggle.touchCards(),
          (true, false) => toggle.cards(),
          (false, true) => toggle.touchTable(),
          (false, false) => toggle.table(),
        };
        expect(marks.showsCards, cards, reason: name);
        expect(marks.rowCount, 3, reason: name);
      }
    });
  }

  testWidgets('the table has the switch in the right corner of its header, '
      'in view while its columns scroll; the cards at the end of their bar', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: AppRoutes.documentJournal(),
      window: WindowSize.phone,
    );
    var table = app.journal.table;
    await table.layoutToggle.touchTable();
    table = app.journal.table;
    final toggle = table.layoutToggle.button.rect;
    final grid = table.rect;
    // In the header row, as tall as its labels: over the first row.
    expect(toggle.top, greaterThanOrEqualTo(grid.top), reason: 'у шапці');
    expect(
      toggle.bottom,
      lessThanOrEqualTo(table.row(0).rect.top + 0.5),
      reason: 'в рядку заголовків',
    );
    expect(toggle.right, closeTo(grid.right, 1), reason: 'у правому куті');

    await table.layoutToggle.touchCards();
    table = app.journal.table;
    final bar = table.cardsSortButton.rect;
    final atEnd = table.layoutToggle.button.rect;
    expect(atEnd.center.dy, closeTo(bar.center.dy, 1), reason: 'поруч');
    // The switch is at the very end of the bar, with only the bar's padding
    // after it.
    expect(
      atEnd.right,
      closeTo(table.rect.right - DsGrid.cellPaddingX, 1.5),
      reason: 'у кінці смуги',
    );
  });
}
