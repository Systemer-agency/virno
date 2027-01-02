// Tests the document form in a small window (1280×700): a posted document shows
// its postings panel and still eight rows of its table part above «Коментар»,
// without scrolling (also a receipt with its taller header, which could
// otherwise show only one row); a type without records keeps its panel folded
// and gives the height to the table; the warnings never take over the form.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Key, Rect;
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../core/ui/form_grid/form_grid_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../harness_core/screen_rules.dart';
import '../../../support/app_fonts.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

/// An invoice with a header of four groups in two columns, like an act of a
/// civil contract: taller than a laptop screen leaves room for. `doc.get`
/// returns [doc].
FakeRpc _tallRpc(JsonMap doc) {
  final tall = {
    ...salesInvoiceMeta,
    'fields': [
      ...salesInvoiceMeta['fields']! as List,
      for (var i = 1; i <= 10; i++)
        {
          'name': 'extra$i',
          'label': 'Реквізит $i',
          'kind': i.isEven ? 'DATE' : 'STRING',
          'facet': ['Строки', 'Податки', 'Підписи'][i % 3],
        },
    ],
  };
  return standardRpc()
    ..onValue('meta.documentTypes', [tall, ...documentTypes.skip(1)])
    ..onValue('doc.get', doc);
}

/// [doc] with [goods] rows of goods.
JsonMap _withGoods(JsonMap doc, int goods) {
  final row = (asJsonMap(doc['tables'])['goods']! as List).first;
  return {
    ...doc,
    'tables': {
      'goods': [for (var i = 0; i < goods; i++) row],
      'services': <JsonMap>[],
    },
  };
}

/// The number of rows of fields in the first column that lie wholly inside the
/// pane of the header.
int _wholeRows(FormBodyHarness body) {
  final pane = body.fieldsPane.rect;
  final units = body.units;
  final left = units.map((u) => u.left).reduce((a, b) => a < b ? a : b);
  return units
      .where(
        (u) =>
            u.left == left &&
            u.top >= pane.top - 0.5 &&
            u.bottom <= pane.bottom + 0.5,
      )
      .length;
}

void main() {
  // The heights of a low window are measured with the fonts of the app: the
  // square test font doubles the width of the text and wraps the title bar.
  setUpAll(loadAppFonts);

  testWidgets('1280×700: a posted document of twelve rows keeps eight of '
      'them in sight above the postings panel, which stays open', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('doc.get', _withGoods(invoiceJson(status: 'POSTED'), 12));
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    final form = app.documentForm;
    expect(
      app.screen.shownRows('goods'),
      greaterThanOrEqualTo(DsForm.tableBudgetRows),
    );
    expect(form.split.isCollapsed, isFalse);
    // 1920×1080: most of them, in the roomy rows of «Звичайна» density
    tester.view.physicalSize = const Size(1920, 1080);
    await tester.pumpAndSettle();
    expect(app.screen.shownRows('goods'), greaterThanOrEqualTo(10));
  });

  testWidgets('a window lower than 800 px gives its height to the rows: dense '
      'table parts, «Коментар» beside its box, a lower head with the state beside '
      'the number and smaller buttons', (tester) async {
    final rpc = standardRpc()
      ..onValue('doc.get', _withGoods(invoiceJson(status: 'POSTED'), 2));
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    // The name of «Коментар» and its box, and the height of a title button.
    (Rect, Rect, double) look() {
      final parts = form.comment.layout;
      return (
        parts['text:Коментар']!,
        parts.entries.firstWhere((e) => e.key.startsWith('input:')).value,
        app.screen
            .byKey(WidgetHarness.kind, const Key('action-post'))
            .size
            .height,
      );
    }

    // Whether «Проведено» is on the line of the number and the date, and how low
    // the title of the page ends.
    (bool, double) head() => (
      (form.status.rect.center.dy - form.page.subtitleText.rect.center.dy)
              .abs() <
          DsSpace.sm,
      form.page.titleText.rect.bottom,
    );

    tester.view.physicalSize = const Size(1920, 1080);
    await tester.pumpAndSettle();
    var (name, box, button) = look();
    final (besideNumber, roomyHead) = head();
    expect(form.table().gridSize, DsGridSize.roomy);
    expect(name.bottom, lessThanOrEqualTo(box.top + 0.5));
    expect(button, DsSize.button);
    expect(besideNumber, isFalse);

    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    (name, box, button) = look();
    final (besideNumberLow, lowHead) = head();
    expect(form.table().gridSize, DsGridSize.dense);
    expect(name.right, lessThanOrEqualTo(box.left));
    expect(button, DsSize.compactButton);
    expect(besideNumberLow, isTrue);
    expect(lowHead, lessThan(roomyHead));
  });

  // A document in a currency has six totals in two lines under the table. At
  // 1280×700 the window folds the postings panel to its tabs to keep the eight
  // rows, and the user can still open it.
  testWidgets('1280×700, a footer of two lines: the panel folds to keep the '
      'rows, Ctrl+Shift+D opens it at its least height', (tester) async {
    final doc = _withGoods(invoiceJson(status: 'POSTED'), 12);
    doc['totals'] = {
      ...asJsonMap(doc['totals']),
      'totalUah': '12345678.90',
      'baseUah': '10288065.75',
      'vatUah': '2057613.15',
    };
    final rpc = standardRpc()..onValue('doc.get', doc);
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    final form = app.documentForm;
    expect(
      app.screen.shownRows('goods'),
      greaterThanOrEqualTo(DsForm.tableBudgetRows),
    );
    final folded = form.split.rect.bottom - form.comment.rect.bottom;
    await app.screen.keys.ctrlShift(LogicalKeyboardKey.keyD);
    await tester.pumpAndSettle();
    // Open, the panel takes its height under the form.
    expect(
      form.split.rect.bottom - form.comment.rect.bottom,
      greaterThan(folded + DsSize.gridRow),
    );
  });

  // The declaration of the single tax showed 3 of its 31 rows at 1280×700 under
  // an empty panel «Документ не формує проводок». The bar over the page, which
  // comes with the strip of icons, takes the height of one row.
  for (final (:pinned, :rows) in [
    // Beside the whole menu the four fields of the header take two rows.
    (pinned: true, rows: 9),
    (pinned: false, rows: 11),
  ]) {
    testWidgets('a type without records (movements NONE): the panel stands '
        'folded to its tabs and the table part shows at least $rows rows at '
        '1280×700 beside the ${pinned ? 'whole menu' : 'strip of icons'}', (
      tester,
    ) async {
      // The header of a declaration: two fields, no groups.
      final none = {
        ...salesInvoiceMeta,
        'movements': 'NONE',
        'fields': (salesInvoiceMeta['fields']! as List).take(2).toList(),
      };
      final rpc = standardRpc()
        ..onValue('meta.documentTypes', [none, ...documentTypes.skip(1)])
        ..onValue('doc.get', _withGoods(invoiceJson(status: 'POSTED'), 31));
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents/$invoiceId',
        foldedMenu: !pinned,
      );
      tester.view.physicalSize = const Size(1280, 700);
      await tester.pumpAndSettle();
      final form = app.documentForm;
      expect(form.split.isCollapsed, isTrue);
      expect(app.screen.shownRows('goods'), greaterThanOrEqualTo(rows));
      // The table part reaches down to the footer, with no empty band under it.
      expect(app.screen.stripBreaches(), isEmpty);
      // The user opens the panel: it opens, and the choice is kept.
      await form.split.toggle();
      expect(form.split.isCollapsed, isFalse);
    });
  }

  // Eight warnings of four lines each took the whole window of a payroll
  // accrual at 1280×700.
  testWidgets('eight warnings: the strip takes at most a quarter of the '
      'window, the table part and the totals stay in sight; the same text '
      'is said once', (tester) async {
    final doc = {
      ..._withGoods(invoiceJson(status: 'POSTED'), 12),
      'warnings': [
        for (var i = 1; i <= 8; i++)
          {
            'field': 'goods',
            'message':
                'Працівник $i: базовий місяць індексації — грудень 2026, '
                'місяць прийняття. Штатного розпису в програмі немає, тож '
                'посадовий оклад не порівнюється з попереднім за посадою; '
                'якщо оклад підвищено, базовий місяць — місяць підвищення.',
          },
        for (var i = 0; i < 3; i++)
          {'field': 'goods', 'message': 'Однакове попередження'},
      ],
    };
    final rpc = standardRpc()..onValue('doc.get', doc);
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    final form = app.documentForm;
    final window = app.screen.window;
    expect(
      form.banner.rect.height,
      lessThanOrEqualTo(window.height * 0.25),
      reason: form.banner.message,
    );
    expect(form.table().isVisible, isTrue);
    expect(form.comment.isVisible, isTrue);
    expect(app.screen.shownRows('goods'), greaterThanOrEqualTo(3));
    // The banner shows the first of nine: the eight texts, plus the three
    // identical ones said once.
    expect(form.banner.message, startsWith('Працівник 1:'));
    final more = form.banner.buttons.single;
    expect(more.label, 'Ще 8');
    // «Ще 8» shows all of them in the strip's own scroll, still at most a
    // quarter.
    await more.tap();
    await form.settle();
    expect(form.warnings.messages, hasLength(9));
    expect(form.warnings.messages.last, 'Однакове попередження (×3)');
    // The strip is above the form (and the thin bar of a request), so the
    // height it takes is measured down to the form.
    expect(
      form.split.rect.top - form.warnings.rect.top,
      lessThanOrEqualTo(window.height * 0.25 + DsSpace.xs),
    );
    expect(form.table().isVisible, isTrue);
    expect(form.comment.isVisible, isTrue);
  });

  // The pane of the header ends under a whole row at every size, also while the
  // window is resized. Otherwise, at 1440×810, the tabs of the table parts cut
  // «Роботи виконано з / по» of an act of a civil contract in two (with «Також
  // відкрито»), and the hint under «Договір» of a tax invoice (without).
  testWidgets('the header is never cut across by the table parts: 1280×700, '
      '1440×810, 1440×900, 1920×1080 and resizing between them', (
    tester,
  ) async {
    final rpc = _tallRpc(invoiceJson(status: 'POSTED'));
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    // «Також відкрито» above the form, as in the report
    app.feed.setPresence('document:$invoiceId', [
      {'sessionId': 's-oleg', 'name': 'Олег Петренко', 'mode': 'view'},
    ]);
    await tester.pumpAndSettle();
    expect(app.screen, showsText('Також відкрито: Олег Петренко'));
    for (final size in const [
      Size(1440, 810),
      Size(1280, 700),
      Size(1440, 900),
      Size(1920, 1080),
      Size(1280, 640),
      Size(1440, 810),
    ]) {
      tester.view.physicalSize = size;
      await tester.pumpAndSettle();
      final body = app.screen.first(FormBodyHarness.kind);
      expect(body.units, isNotEmpty, reason: '$size');
      expect(body.cutUnits, isEmpty, reason: '$size');
    }
  });

  // While the table part is empty or short, the header shows as many whole rows
  // of fields as fit, and the table keeps its tabs, the grid header and a row;
  // a long table part keeps three rows in sight.
  testWidgets('1280×700: an empty table part leaves the header at least three '
      'rows of fields and keeps its tabs and a row in sight', (tester) async {
    final empty = _withGoods(invoiceJson(status: 'POSTED'), 0);
    final app = await pumpApp(
      tester,
      _tallRpc(empty),
      location: '/documents/$invoiceId',
      window: const Size(1280, 700),
    );
    final body = app.screen.first(FormBodyHarness.kind);
    expect(body.cutUnits, isEmpty);
    expect(_wholeRows(body), greaterThanOrEqualTo(3));
    final form = app.documentForm;
    // The tabs with «Додати рядок» and the grid header stay in sight.
    expect(form.table().isVisible, isTrue);
    expect(
      form.comment.rect.top - form.table().rect.top,
      greaterThanOrEqualTo(DsSize.gridHeader + DsSize.gridRow),
    );
  });

  testWidgets('1280×700: a table part of ten rows keeps eight of them in '
      'sight under a tall header', (tester) async {
    final long = _withGoods(invoiceJson(status: 'POSTED'), 10);
    final app = await pumpApp(
      tester,
      _tallRpc(long),
      location: '/documents/$invoiceId',
    );
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    final body = app.screen.first(FormBodyHarness.kind);
    expect(body.cutUnits, isEmpty);
    expect(
      app.screen.shownRows('goods'),
      greaterThanOrEqualTo(DsForm.tableBudgetRows),
    );
  });

  // The pane ends under its last whole row at every size. Otherwise, at 1280
  // with the panel of a module open, a form under two strips (the error of the
  // save and one more) shows an empty place where «Склад» stands: the edge of
  // the pane cuts the field, so it is not drawn, but the pane keeps the room it
  // stands in.
  testWidgets('two strips beside the panel of a module: the header shows no '
      'empty band where a row cut by the edge stood, at 1280×680, 1280×700 '
      'and 1280×800', (tester) async {
    final rpc = _tallRpc(invoiceJson())
      ..on('doc.recalculate', (p) => recalcInvoice(asJsonMap(p['doc'])))
      ..onError(
        'doc.save',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Перевірте заповнення полів',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'extra1', 'message': 'Не заповнено поле «Реквізит 1»'},
            ],
          },
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      window: const Size(1280, 700),
      modules: withTestPanel(),
    );
    app.feed.setPresence('document:$invoiceId', [
      {'sessionId': 's-oleg', 'name': 'Олег Петренко', 'mode': 'view'},
    ]);
    await tester.pumpAndSettle();
    final form = app.documentForm;
    await form.postButton.tap();
    await form.settle();
    expect(form.errorNote.exists, isTrue);
    expect(app.screen, showsText('Також відкрито: Олег Петренко'));
    await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, '');
    expect(app.shell.docks.shownDock, 'test_panel');
    // The error put the keyboard into a field low in the header, and the fields
    // scrolled to it. The pane is fitted to its rows as they are unscrolled, so
    // the check scrolls it back to its top before reading it.
    await app.screen.first(FormBodyHarness.kind).scrollToStart();
    for (final size in const [
      Size(1280, 680),
      Size(1280, 700),
      Size(1280, 800),
      Size(1280, 640),
    ]) {
      tester.view.physicalSize = size;
      await tester.pumpAndSettle();
      final body = app.screen.first(FormBodyHarness.kind);
      expect(body.units, isNotEmpty, reason: '$size');
      expect(body.cutUnits, isEmpty, reason: '$size');
      // The gap under the last row alone. A pane so low that one row fits it
      // keeps the height of the tallest row (the one with the message), or that
      // row would never be read whole.
      final least = body.tallestUnit + DsForm.labelRoom + DsSpace.lg;
      if (body.fieldsPane.rect.height > least + 0.5) {
        expect(
          body.bandUnderUnits,
          lessThanOrEqualTo(DsSpace.lg + 0.5),
          reason: '$size',
        );
      } else {
        expect(body.units, hasLength(1), reason: '$size');
        await body.scrollToTallestUnit();
        expect(body.cutUnits, isEmpty, reason: '$size');
        expect(
          body.units.map((u) => u.height),
          contains(body.tallestUnit),
          reason: '$size: the row with the message is read whole',
        );
      }
    }
  });

  // The hint under «Контрагент» is two lines: with a row under the short table
  // kept for the next one, the field was cut off the pane.
  testWidgets('1280×700: a locked document keeps no empty row under its short '
      'table, so a field with a long hint stays in sight', (tester) async {
    final doc = _withGoods(invoiceJson(status: 'POSTED'), 1);
    doc['fieldStates'] = {
      '': {'readOnly': true, 'hint': 'Період закрито до 31.03.2026'},
      'counterparty': {
        'readOnly': true,
        'hint':
            'На підставі цього документа введено «Податкова накладна '
            'ПН-000034 від 20.12.2025»: поки вони проведені, поле не '
            'змінюється',
      },
    };
    final app = await pumpApp(
      tester,
      _tallRpc(doc),
      location: '/documents/$invoiceId',
    );
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    // The number with the date, then «Контрагент» with its hint.
    expect(_wholeRows(app.documentForm.body), greaterThanOrEqualTo(2));
  });
}
