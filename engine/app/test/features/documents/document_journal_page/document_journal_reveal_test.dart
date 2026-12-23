import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/storage/key_value_store.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// After a form opened from the journal closes, the journal puts the cursor on
/// its document or explains that the document is outside the filter.
JsonMap _row(String id, String number, String date, {String total = '1.00'}) =>
    {
      'id': id,
      'type': 'trade.sales_invoice',
      'typeLabel': 'Реалізація товарів і послуг',
      'number': number,
      'date': date,
      'status': 'DRAFT',
      'deletionMark': false,
      'total': total,
      r'counterparty$': 'ТОВ «Альфа»',
      'comment': '',
    };

/// The document that the form closes with: «НТ-000001 від 30.10.2026» by
/// default (a new receipt in a demo database whose working period is closed).
Document _saved({
  String id = invoiceId,
  String date = '2026-10-30',
  String number = 'НТ-000001',
  String status = 'POSTED',
}) => Document.fromJson({
  ...invoiceJson(),
  'id': id,
  'date': date,
  'number': number,
  'status': status,
});

/// What `doc.save` answers for the first save of a new document.
JsonMap _savedJson({String date = '2026-10-30', String number = 'НТ-000001'}) =>
    {...invoiceJson(), 'date': date, 'number': number};

/// Saves the open new document (Ctrl+S) and closes the form (Esc), as the
/// accountant does: the form replaces its route after the first save, then
/// reports the saved document and pops.
Future<void> _saveAndClose(TestApp app, {void Function()? onSaved}) async {
  final keys = app.screen.keys;
  await keys.save();
  onSaved?.call();
  await keys.escape();
}

FakeRpc _rpc(Object? Function(JsonMap params) docList) => standardRpc()
  ..on('doc.list', docList)
  ..onValue('doc.get', invoiceJson())
  ..onValue('doc.new', invoiceJson(id: null))
  ..onValue('doc.movements.get', movementsJson)
  ..onValue('period.lock.get', {'org': orgId, 'lockDate': null});

void main() {
  testWidgets('the document of a closed form is selected, loading the page '
      'it is on', (tester) async {
    final all = [
      for (var i = 0; i < 150; i++)
        _row('doc-$i', 'РН-${i.toString().padLeft(6, '0')}', '2026-03-15'),
    ];
    final rpc = _rpc((p) {
      final offset = p['offset'] as int? ?? 0;
      return {
        'items': all.skip(offset).take(100).toList(),
        'total': all.length,
      };
    });
    final app = await pumpApp(tester, rpc, location: '/documents');
    expect(app.journal.selectedId, 'doc-0');

    await app.journal.keys.enter();
    expect(app.location, '/documents/doc-0');
    await app.closeFormReporting(
      _saved(id: 'doc-120', date: '2026-03-15', number: 'РН-000120'),
    );

    expect(app.location, '/documents');
    expect(rpc.paramsOf('doc.list').last['offset'], 100);
    expect(app.journal.selectedId, 'doc-120');
    expect(app.journal.outsideBanner, isNotShown);
  });

  testWidgets('closing an unchanged document puts the cursor back on it '
      '(З-25)', (tester) async {
    final rows = [
      _row('doc-a', 'РН-000001', '2026-03-02'),
      _row('doc-b', 'РН-000002', '2026-03-03'),
      _row('doc-c', 'РН-000003', '2026-03-04'),
    ];
    final rpc = _rpc((_) => {'items': rows, 'total': 3});
    final app = await pumpApp(tester, rpc, location: '/documents');
    final keys = app.journal.keys;
    await keys.send(LogicalKeyboardKey.arrowDown);
    await keys.send(LogicalKeyboardKey.arrowDown);
    await keys.enter();
    expect(app.location, '/documents/doc-c');
    // The form closes without a document (e.g. an older form).
    app.router.pop();
    await app.screen.settle();
    expect(app.journal.selectedId, 'doc-c');
  });

  testWidgets('a document outside the working period: the strip; «Перейти '
      'до …» switches the working period and selects it', (tester) async {
    final rpc = _rpc(
      (p) => p['from'] == '2026-10-01'
          ? {
              'items': [
                _row('doc-x', 'РН-000009', '2026-10-02'),
                _row(invoiceId, 'НТ-000001', '2026-10-30'),
              ],
              'total': 2,
            }
          : {
              'items': [_row('doc-a', 'РН-000001', '2026-03-02')],
              'total': 1,
            },
    );
    rpc.onValue('doc.save', _savedJson());
    final app = await pumpApp(tester, rpc, location: '/documents');
    await app.journal.keys.insertRow();
    await app.journal.createTypeDialog.choose('trade.sales_invoice');
    await _saveAndClose(app);

    const text =
        'Записаний документ НТ-000001 від 30.10.2026 не входить у відбір '
        '01.03.2026–31.03.2026.';
    final journal = app.journal;
    expect(journal.outsideBanner.message, text);
    expect(app.screen, showsText(text));
    expect(journal.outsideWidenButton.label, 'Розширити відбір');
    expect(app.screen, showsText('Розширити відбір'));
    expect(journal.outsideShowButton.label, 'Перейти до жовтня 2026');
    await journal.outsideShowButton.tap();

    expect(app.store.getString(StoreKeys.period), '2026-10');
    expect(app.screen, showsText('Жовтень 2026'));
    expect(rpc.lastParams('doc.list')['from'], '2026-10-01');
    expect(rpc.lastParams('doc.list')['to'], '2026-10-31');
    expect(journal.selectedId, invoiceId);
    expect(journal.outsideBanner, isNotShown);
  });

  testWidgets(
    'after the form closes the keyboard is in the table, also when «Створити» had the focus and the document is outside the filter',
    (tester) async {
      final rows = [_row('doc-a', 'РН-000001', '2026-03-02')];
      final rpc = _rpc((_) => {'items': rows, 'total': 1});
      rpc.onValue('doc.save', _savedJson());
      final app = await pumpApp(tester, rpc, location: '/documents');
      final journal = app.journal;
      // A click on a button in the web's semantics mode focuses it.
      await journal.createButton.focus();
      expect(journal.createButton.hasFocus, isTrue);
      await journal.createButton.keys.enter();
      await journal.createTypeDialog.choose('trade.sales_invoice');
      await _saveAndClose(app);

      expect(app.location, '/documents');
      expect(journal.outsideBanner, isShown);
      expect(journal.table.hasFocus, isTrue);
      expect(journal.createButton.hasFocus, isFalse);
      // Enter opens the document under the cursor, not «Створити».
      await journal.keys.enter();
      expect(app.location, '/documents/doc-a');
    },
  );

  testWidgets('«Довільний» filter: «Показати» takes the month of the '
      'document, the working period stays', (tester) async {
    final rpc = _rpc(
      (p) => {
        'items': [
          _row('doc-a', 'РН-000001', '2025-06-02'),
          if (p['to'] == '2026-10-31' || p['to'] == '2026-10-30')
            _row(invoiceId, 'НТ-000001', '2026-10-30'),
        ],
        'total': 2,
      },
    );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents',
      store: {
        'session.period': '2025-12',
        'ui.pref.journal.filter.all':
            '{"mode":"custom","from":"2025-01-01","to":"2025-12-31"}',
      },
    );
    await app.journal.keys.enter();
    await app.closeFormReporting(_saved());
    const text =
        'Записаний документ НТ-000001 від 30.10.2026 не входить у відбір '
        '01.01.2025–31.12.2025.';
    final journal = app.journal;
    expect(journal.outsideBanner.message, text);
    expect(app.screen, showsText(text));

    expect(journal.outsideShowButton.label, 'Показати');
    await journal.outsideShowButton.tap();
    expect(rpc.lastParams('doc.list')['from'], '2026-10-01');
    expect(rpc.lastParams('doc.list')['to'], '2026-10-31');
    expect(app.store.getString(StoreKeys.period), '2025-12');
    expect(journal.selectedId, invoiceId);
  });

  testWidgets('«Розширити відбір» adds the date of the document to the '
      'range', (tester) async {
    final rpc = _rpc(
      (p) => {
        'items': [
          _row('doc-a', 'РН-000001', '2026-03-02'),
          if (p['to'] == '2026-10-30')
            _row(invoiceId, 'НТ-000001', '2026-10-30'),
        ],
        'total': 2,
      },
    );
    final app = await pumpApp(tester, rpc, location: '/documents');
    await app.journal.keys.enter();
    await app.closeFormReporting(_saved());

    final journal = app.journal;
    expect(journal.outsideWidenButton.label, 'Розширити відбір');
    await journal.outsideWidenButton.tap();
    expect(rpc.lastParams('doc.list')['from'], '2026-03-01');
    expect(rpc.lastParams('doc.list')['to'], '2026-10-30');
    expect(journal.selectedId, invoiceId);
    // The widened range is a «Довільний» filter of the journal.
    expect(app.store.getString('ui.pref.journal.filter.all'), isNotNull);
    expect(app.store.getString(StoreKeys.period), '2026-03');
  });

  testWidgets('a status filter that hides the document is named in the '
      'strip and «Показати» drops it', (tester) async {
    final rpc = _rpc(
      (p) => {
        'items': [
          if (p['status'] == null)
            _row(invoiceId, 'РН-000012', '2026-03-15')
          else
            _row('doc-a', 'РН-000001', '2026-03-02'),
        ],
        'total': 1,
      },
    );
    final app = await pumpApp(tester, rpc, location: '/documents');
    final journal = app.journal;
    await journal.filterStatus('Чернетки');
    await journal.keys.enter();
    await app.closeFormReporting(
      _saved(date: '2026-03-15', number: 'РН-000012'),
    );
    const text =
        'Записаний документ РН-000012 від 15.03.2026 не входить у відбір '
        'за станом «Чернетки».';
    expect(journal.outsideBanner.message, text);
    expect(app.screen, showsText(text));
    expect(journal.outsideWidenButton, isNotShown);
    expect(app.screen, hidesText('Розширити відбір'));
    expect(journal.outsideShowButton.label, 'Показати');
    await journal.outsideShowButton.tap();
    expect(rpc.lastParams('doc.list').containsKey('status'), isFalse);
    expect(journal.selectedId, invoiceId);
  });

  testWidgets('a new document saved once (the form replaced its route) is '
      'still selected after the form closes', (tester) async {
    final rpc = _rpc(
      (_) => {
        'items': [
          _row('doc-a', 'РН-000001', '2026-03-02'),
          _row(invoiceId, 'РН-000012', '2026-03-15'),
        ],
        'total': 2,
      },
    );
    rpc.onValue(
      'doc.save',
      _savedJson(date: '2026-03-15', number: 'РН-000012'),
    );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents?type=trade.sales_invoice',
    );
    await app.journal.keys.insertRow();
    expect(app.location, '/documents/new/trade.sales_invoice');
    // After the first save the form replaces its route: go_router then
    // never completes the future of the journal's `push`.
    await _saveAndClose(
      app,
      onSaved: () {
        expect(app.location, '/documents/$invoiceId');
      },
    );
    expect(app.location, '/documents?type=trade.sales_invoice');
    expect(app.journal.selectedId, invoiceId);
  });

  group('the mark «just changed»', () {
    List<JsonMap> rows() => [
      _row('doc-a', 'РН-000001', '2026-03-02'),
      _row('doc-b', 'РН-000002', '2026-03-03'),
      _row('doc-c', 'РН-000003', '2026-03-04'),
    ];

    testWidgets('a document posted in its form: its row is marked when the '
        'journal comes back', (tester) async {
      final list = rows();
      final rpc = _rpc((_) => {'items': list, 'total': list.length});
      final app = await pumpApp(tester, rpc, location: '/documents');
      final journal = app.journal;
      await journal.keys.send(LogicalKeyboardKey.arrowDown);
      await journal.keys.enter();
      expect(app.location, '/documents/doc-b');
      // The form posted it, so the server returns the row again.
      list[1] = {
        ...list[1],
        'status': 'POSTED',
        'updatedAt': '2026-03-03T10:00:00Z',
      };
      await app.closeFormReporting(
        _saved(id: 'doc-b', date: '2026-03-03', number: 'РН-000002'),
      );
      expect(journal.selectedId, 'doc-b');
      expect(journal.lastMarkedIds, ['doc-b']);
    });

    testWidgets('a document closed without a change: the cursor comes back, '
        'no mark', (tester) async {
      final list = rows();
      final rpc = _rpc((_) => {'items': list, 'total': list.length});
      final app = await pumpApp(tester, rpc, location: '/documents');
      final journal = app.journal;
      await journal.keys.send(LogicalKeyboardKey.arrowDown);
      await journal.keys.enter();
      await app.closeFormReporting(
        _saved(id: 'doc-b', date: '2026-03-03', number: 'РН-000002'),
      );
      expect(journal.selectedId, 'doc-b');
      expect(journal.lastMarkedIds, isEmpty);
    });

    testWidgets('a new document: its row is marked', (tester) async {
      final list = rows();
      final rpc = _rpc((_) => {'items': list, 'total': list.length});
      rpc.onValue('doc.save', _savedJson(date: '2026-03-05'));
      final app = await pumpApp(tester, rpc, location: '/documents');
      final journal = app.journal;
      await journal.keys.insertRow();
      await journal.createTypeDialog.choose('trade.sales_invoice');
      await _saveAndClose(
        app,
        onSaved: () => list.add(_row(invoiceId, 'НТ-000001', '2026-03-05')),
      );
      expect(app.location, '/documents');
      expect(journal.selectedId, invoiceId);
      expect(journal.lastMarkedIds, [invoiceId]);
    });

    testWidgets('posted from the journal: the row under the cursor is marked', (
      tester,
    ) async {
      final list = rows();
      final rpc = _rpc((_) => {'items': list, 'total': list.length})
        ..on('doc.post', (p) {
          list[0] = {...list[0], 'status': 'POSTED'};
          return invoiceJson(status: 'POSTED');
        });
      final app = await pumpApp(tester, rpc, location: '/documents');
      final journal = app.journal;
      expect(journal.lastMarkedIds, isEmpty);
      await journal.keys.submit();
      expect(rpc.lastParams('doc.post'), {'id': 'doc-a'});
      expect(journal.selectedId, 'doc-a');
      expect(journal.lastMarkedIds, ['doc-a']);
    });

    testWidgets('the rows read again show the line under the header', (
      tester,
    ) async {
      final list = rows();
      final hold = Completer<void>();
      var held = false;
      final rpc = _rpc((_) async {
        if (held) await hold.future;
        return {'items': list, 'total': list.length};
      });
      final app = await pumpApp(tester, rpc, location: '/documents');
      final journal = app.journal;
      expect(journal.reloading, isFalse);
      held = true;
      HarnessSettle.oneFrame();
      await journal.keys.chord([
        LogicalKeyboardKey.control,
        LogicalKeyboardKey.shift,
      ], LogicalKeyboardKey.f5);
      await tester.pump();
      expect(journal.reloading, isTrue);
      hold.complete();
      HarnessSettle.reset();
      await app.screen.settle();
      expect(journal.reloading, isFalse);
    });
  });
}
