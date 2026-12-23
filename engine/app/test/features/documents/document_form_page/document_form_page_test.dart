import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc({String status = 'DRAFT'}) => standardRpc()
  ..onValue('doc.get', invoiceJson(status: status))
  ..on('doc.save', (p) {
    // Emulates the server: numbering on first save, version bump, posting.
    final doc = recalcInvoice(asJsonMap(p['doc']));
    final number = doc['number']?.toString() ?? '';
    return {
      ...doc,
      'number': number.isEmpty ? 'РН-000013' : number,
      'version': ((doc['version'] as int?) ?? 0) + 1,
      'status': p['post'] == true ? 'POSTED' : 'DRAFT',
    };
  });

void main() {
  testWidgets('form renders header, tabular section and totals from metadata', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    // The document kind is the title, and the number and date are on a separate
    // line.
    expect(form.title, 'Реалізація товарів і послуг');
    expect(form.subtitle, 'РН-000012 від 15.03.2026');
    expect(form.field('counterparty').text, 'ТОВ «Альфа»');
    expect(form.field('warehouse').text, 'Основний склад');
    expect(form.field('vatMode').text, 'Зверху');
    expect(form.tableTab('goods').text, 'Товари (1)');
    expect(form.tableTab('services').text, 'Послуги (0)');
    final goods = form.table('goods');
    expect(goods.cell(0, 'Номенклатура').text, 'Стілець офісний');
    expect(goods.cell(0, 'Кількість').text, '2,000');
    expect(goods.cell(0, 'Ціна').text, '600,0000');
    expect(goods.cell(0, 'Сума').text, '1 200,00');
    expect(form.hasTotal('total'), isTrue);
    expect(form.total('total'), '1 440,00');
    expect(form.total('vat'), '240,00');
    // The strip is `status:totals` in the semantics tree, and each value is
    // `status:totals.<key>` with its caption and value, so the Playwright
    // harness need not guess the strip by the shape of its text.
    expect(form.hasId('status:totals'), isTrue);
    expect(form.totalKeys, containsAll(['vat', 'total']));
    for (final key in form.totalKeys) {
      expect(
        form.totalFigure(key),
        '${form.totalLabel(key)}\n${form.total(key)}',
      );
    }
  });

  testWidgets('editing a quantity in the grid recalculates on the server', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    final goods = form.table('goods');
    // Focus the quantity cell and type over it.
    await goods.select(0, 'Кількість');
    await goods.typeKeys('3');
    expect(goods.editor, isShown);
    await goods.enter();

    final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    final row = asJsonMap(
      asJsonList(asJsonMap(sent['tables'])['goods']).single,
    );
    expect(row['qty'], '3.000');
    // 3 × 600.0000 = 1800.00; VAT 20 % = 360.00; total 2160.00.
    expect(goods.cell(0, 'Сума').text, '1 800,00');
    expect(form.total('total'), '2 160,00');
    expect(form.title, 'Реалізація товарів і послуг *'); // dirty marker
  });

  testWidgets('invalid number in a cell is rejected and the value kept', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = app.documentForm.table('goods');
    await goods.select(0, 'Ціна');
    await goods.enter();
    await goods.editor.enterText('дорого');
    await goods.enter();
    // The cell is still being edited, and nothing has been sent.
    expect(goods.editor, isShown);
    expect(rpc.count('doc.recalculate'), 0);
    await goods.cancelEdit();
    expect(goods.cell(0, 'Ціна').text, '600,0000');
  });

  testWidgets('Ins adds a row; reference cell opens the picker', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    final goods = form.table('goods');
    await goods.select(0, 'Номенклатура');
    await goods.insertRow();
    expect(form.tableTab('goods').text, 'Товари (2)');

    await goods.openPicker();
    final picker = app.screen.picker;
    expect(picker.title, 'Вибір: Номенклатура');
    await picker.keys.arrowDown();
    await picker.chooseSelected();
    expect(goods.cell(1, 'Номенклатура').text, 'Стіл письмовий');
    final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    final rows = asJsonList(asJsonMap(sent['tables'])['goods']);
    expect(asJsonMap(rows[1])['item'], itemTableId);
    expect(asJsonMap(rows[1])[r'item$'], 'Стіл письмовий');

    // Del removes the current row.
    await goods.deleteRow();
    expect(form.tableTab('goods').text, 'Товари (1)');
  });

  testWidgets('Ctrl+Enter posts via doc.save {post: true} and closes the '
      'form', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    // «Провести ▾»: its main part posts and closes, as its tooltip says.
    expect(form.postButton.label, 'Провести');
    expect(form.postButton.tooltip, 'Провести і закрити (Ctrl+Enter)');
    await form.post();
    expect(rpc.lastParams('doc.save')['post'], isTrue);
    expect(app.screen.snack.message, 'Документ проведено');
    // «Провести і закрити»: back to the journal.
    expect(app.documentForm, isNotShown);
    expect(app.location, startsWith('/documents'));
  });

  testWidgets(
    'Ctrl+Enter: the warnings of the posted document go into the snack bar — the form closes',
    (tester) async {
      const limit =
          'Використано 94,14 % ліміту доходу 3 групи: до перевищення '
          'лишилося 591 049,00 грн (п. 291.4 ПКУ)';
      final rpc = _rpc()
        ..on('doc.save', (p) {
          final doc = recalcInvoice(asJsonMap(p['doc']));
          return {
            ...doc,
            'version': ((doc['version'] as int?) ?? 0) + 1,
            'status': 'POSTED',
            'warnings': [
              {'field': 'amount', 'message': limit},
            ],
          };
        });
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      await app.documentForm.post();
      expect(
        app.screen.snack.message,
        'Документ проведено з попередженням: $limit',
      );
      expect(app.documentForm, isNotShown);
    },
  );

  testWidgets(
    'Записати on a posted document re-posts it; Розпровести unposts',
    (tester) async {
      // The server reports what a draft cannot do (`availableActions`).
      final rpc = _rpc(status: 'POSTED')
        ..onValue('doc.unpost', {
          ...invoiceJson(),
          'availableActions': [
            {
              'id': 'unpost',
              'enabled': false,
              'reason': 'Документ не проведено',
            },
          ],
        });
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      // «Провести ▾» → «Записати»
      await form.saveFromMenu();
      expect(rpc.lastParams('doc.save')['post'], isTrue);
      expect(form.unpostButton.label, 'Скасувати проведення');
      // A destructive command of the model asks its confirmation question
      // first.
      await form.unpostButton.tap();
      final ask = app.screen.confirmDialog;
      expect(ask.title, 'Скасувати проведення?');
      await ask.confirm();
      expect(rpc.lastParams('doc.unpost'), {'id': invoiceId});
      expect(form.status.label, 'Чернетка');
      // A draft has it in «⋮», unavailable with the server's reason.
      expect(form.unpostButton, isNotShown);
      final menu = await form.openMore();
      final unpost = menu.item(const Key('doc-unpost'));
      expect(unpost.isEnabled, isFalse);
      expect(app.screen, showsTooltip('Документ не проведено'));
    },
  );

  testWidgets(
    'a frozen posted document: «Скасувати проведення» and «Позначити на '
    'вилучення» are off with the reason the server would refuse with',
    (tester) async {
      // The withdrawal rule (a sale changed by an adjustment, a tax invoice
      // registered in ЄРПН) disables both commands on the server; the form
      // shows them greyed out, with that text, and calls nothing.
      const frozen =
          'Ціну цієї реалізації змінено документом Коригування реалізації '
          'КР-000001 від 20.03.2026. Спершу скасуйте проведення коригування '
          'реалізації';
      final rpc = _rpc(status: 'POSTED')
        ..onValue('doc.get', {
          ...invoiceJson(status: 'POSTED'),
          'availableActions': [
            {'id': 'unpost', 'enabled': false, 'reason': frozen},
            {'id': 'markDeletion', 'enabled': false, 'reason': frozen},
          ],
        });
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      // The reason is specific to this command, not one for the whole form, so
      // the button stays.
      expect(form.unpostButton.label, 'Скасувати проведення');
      expect(form.unpostButton.isEnabled, isFalse);
      expect(app.screen, showsTooltip(frozen));
      final menu = await form.openMore();
      final mark = menu.item(const Key('doc-mark-deleted'));
      expect(mark.isEnabled, isFalse);
      expect(app.screen, showsTooltip(frozen, times: null));
      expect(rpc.count('doc.unpost'), 0);
      expect(rpc.count('doc.markDeleted'), 0);
    },
  );

  testWidgets('validation errors appear in the banner and on the cell', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onError(
        'doc.save',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Документ не може бути проведений',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'goods[0].qty',
                'message': 'Недостатньо залишку: є 1,000',
              },
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    await form.postButton.tap();
    // The form stays open: the strip says why, the cell's message appears in
    // the cell (not repeated in the strip), and the focus is there.
    expect(form, isShown);
    expect(form.banner.message, 'Документ не може бути проведений');
    expect(form.banner, hidesText('• Недостатньо залишку: є 1,000'));
    final goods = form.table('goods');
    expect(goods.cellError(0, 'Кількість'), 'Недостатньо залишку: є 1,000');
    expect(app.screen, showsTooltip('Недостатньо залишку: є 1,000'));
    expect(goods.hasFocus, isTrue);
    expect(goods.currentCell.$1, 0);
    expect(goods.currentColumn, startsWith('Кількість'));
  });

  testWidgets('new document: doc.new, first save replaces the URL', (
    tester,
  ) async {
    final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/new/trade.sales_invoice',
    );
    // The working period 2026-03 contains the server date 2026-03-20.
    expect(rpc.lastParams('doc.new'), {
      'type': 'trade.sales_invoice',
      'org': orgId,
      'date': '2026-03-20',
    });
    final form = app.documentForm;
    expect(form, showsTextContaining('(новий)'));
    expect(form.subtitle, contains('(новий)'));
    // «Номер» is empty: the server numbers the document when it is saved.
    expect(form.number.text, isEmpty);
    expect(form.number.isReadOnly, isFalse);
    await form.save();
    expect(rpc.lastParams('doc.save')['post'], isFalse);
    final sent = asJsonMap(rpc.lastParams('doc.save')['doc']);
    expect(sent['id'], draftId);
    expect(sent['version'], 0);
    expect(sent['number'], '');
    expect(app.location, '/documents/$draftId');
    expect(app.documentForm.title, 'Реалізація товарів і послуг');
    expect(app.documentForm.subtitle, startsWith('РН-000013 від'));
  });

  // Ins in a journal opens a new document with the focus in «Дата» and the
  // day's date selected, so the typed date replaces it and no digit goes after
  // it.
  testWidgets('new document: the date typed at once replaces the suggested '
      'one', (tester) async {
    final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/new/trade.sales_invoice',
    );
    final date = app.documentForm.field('date');
    expect(date.hasFocus, isTrue);
    expect(date.text, '15.03.2026');
    await date.keys.typeAtCaret('05032026');
    await app.documentForm.save();
    final sent = asJsonMap(rpc.lastParams('doc.save')['doc']);
    expect(sent['date'], '2026-03-05');
  });

  testWidgets('header reference and comment edits go into the saved document', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    // F4: the picker (a click opens the list under the field).
    await form.field('counterparty').openPicker();
    final picker = app.screen.picker;
    expect(picker.title, 'Вибір: Контрагенти');
    await picker.dismiss();
    await form.comment.enterText('Терміново');
    await form.saveFromMenu();
    final saved = asJsonMap(rpc.lastParams('doc.save')['doc']);
    expect(saved['comment'], 'Терміново');
    expect(asJsonMap(saved['header'])['counterparty'], alphaId);
  });

  testWidgets('panels: movements, related structure and versions', (
    tester,
  ) async {
    final rpc = _rpc(status: 'POSTED')
      ..onValue('doc.movements.get', movementsJson)
      ..onValue('links.get', relatedJson)
      ..onValue('doc.version.list', versionsJson)
      ..onValue('doc.version.get', invoiceJson())
      ..onValue('doc.get', invoiceJson(status: 'POSTED'));
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    final panels = form.panels;

    await form.openPanel('movements');
    expect(rpc.lastParams('doc.movements.get'), {'id': invoiceId});
    expect(panels.content, showsText('ТОВ «Альфа» / Договір № 5'));
    expect(panels.content, showsText('Стілець офісний / Основний склад'));
    expect(panels.content, showsText('Розрахунок «inventory.costing»'));
    await panels.tabs.select('Товари на складах (1)');
    expect(panels.content, showsText('Вибуття'));
    // The header field and the register row.
    expect(app.screen, showsText('Основний склад', times: 2));
    expect(panels.content, showsText('300,00', times: null));

    await panels.showVersions();
    expect(panels.content, showsText('Проведено', times: null));
    expect(panels.content, showsText('Записано'));

    await panels.showRelated();
    expect(
      panels.relatedLines,
      contains('Надходження на банківський рахунок НБ-000004 від 20.03.2026'),
    );
    await panels.openRelated(
      'Надходження на банківський рахунок НБ-000004 від 20.03.2026',
    );
    expect(app.location, '/documents/$paymentId');
  });

  testWidgets('Ввести на підставі opens a new derived document', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('doc.new', {
        'type': 'cash.bank_receipt',
        'org': orgId,
        'date': '2026-03-20',
        'status': 'DRAFT',
        'header': {
          'counterparty': alphaId,
          r'counterparty$': 'ТОВ «Альфа»',
          'amount': '1440.00',
        },
        'tables': <String, Object?>{},
        'totals': <String, Object?>{},
      });
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    await app.documentForm.enterBasedOn('cash.bank_receipt');
    expect(app.location, '/documents/new/cash.bank_receipt?basedOn=$invoiceId');
    expect(rpc.lastParams('doc.new'), {
      'type': 'cash.bank_receipt',
      'org': orgId,
      'basedOn': invoiceId,
      'date': '2026-03-20',
    });
    // The amount header field holds the amount, with digit grouping while it is
    // not being edited.
    expect(app.documentForm.field('amount').text, '1 440,00');
  });

  testWidgets('Копіювати opens the copy; Esc closes a clean form', (
    tester,
  ) async {
    final rpc = _rpc()..onValue('doc.copy', invoiceJson(id: null));
    final app = await pumpApp(tester, rpc, location: '/documents');
    rpc.on('doc.list', (_) => page([]));
    await app.screen.settle();
    app.router.go('/documents/$invoiceId');
    await app.screen.settle();
    await app.documentForm.copy();
    // The copy gets the working date of a new document: the server date
    // 2026-03-20 falls within the working period 2026-03.
    expect(rpc.lastParams('doc.copy'), {'id': invoiceId, 'date': '2026-03-20'});
    expect(app.location, '/documents/new/trade.sales_invoice');
    expect(app.documentForm.subtitle, contains('(новий)'));
    expect(rpc.count('doc.new'), 0); // the copy is used as is

    // A copy is unsaved, so Esc asks for confirmation.
    await app.documentForm.close();
    final ask = app.screen.unsavedDialog(prefix: 'doc-leave');
    expect(ask.title, 'Закрити документ?');
    await ask.discard();
    expect(app.location, '/documents/$invoiceId');
  });

  testWidgets('deletion mark asks for confirmation for posted documents', (
    tester,
  ) async {
    final rpc = _rpc(status: 'POSTED')
      ..onValue('doc.markDeleted', {...invoiceJson(), 'deletionMark': true});
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    await form.toggleDeletionMark();
    final ask = app.screen.confirmDialog;
    expect(ask, showsTextContaining('буде скасовано'));
    expect(ask.confirmButton.label, 'Позначити на вилучення');
    await ask.confirm();
    expect(rpc.lastParams('doc.markDeleted'), {'id': invoiceId, 'mark': true});
    expect(form.status.label, 'Позначено на вилучення');
  });

  // The type has one question («Проведення документа буде скасовано») for every
  // document, but a draft has no posting to cancel, so the form asks according
  // to the state of the document.
  for (final (status, cancels) in [('DRAFT', false), ('POSTED', true)]) {
    testWidgets('marking a ${status.toLowerCase()} for deletion asks by its '
        'state, not by the question of the type', (tester) async {
      final rpc = _rpc(status: status)
        ..onValue('meta.documentTypes', documentTypesWithServerActions)
        ..onValue('doc.markDeleted', {
          ...invoiceJson(status: status),
          'deletionMark': true,
        });
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      await app.documentForm.toggleDeletionMark();
      final ask = app.screen.confirmDialog;
      expect(ask.title, 'Позначити на вилучення?');
      if (cancels) {
        expect(ask, showsTextContaining('проведення буде скасовано'));
      } else {
        expect(ask, hidesTextContaining('скасовано'));
        expect(ask, showsText('Документ буде позначено на вилучення.'));
      }
      await ask.confirm();
      expect(rpc.lastParams('doc.markDeleted'), {
        'id': invoiceId,
        'mark': true,
      });
    });
  }

  testWidgets('load errors are shown with retry', (tester) async {
    final rpc = _rpc()
      ..onError(
        'doc.get',
        const RpcException(
          code: RpcErrorCode.notFound,
          message: 'Документ не знайдено',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/documents/missing');
    final form = app.documentForm;
    expect(form.loadError.message, 'Документ не знайдено');
    rpc.onValue('doc.get', invoiceJson());
    await form.loadError.retry();
    expect(form.subtitle, 'РН-000012 від 15.03.2026');
  });

  testWidgets('subconto cell follows the account; document reference picker', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', [...documentTypes, _manualOperationMeta])
      ..onValue('doc.get', {
        'id': paymentId,
        'type': 'manual_operation',
        'org': orgId,
        'number': 'РО-000001',
        'date': '2026-03-31',
        'status': 'DRAFT',
        'version': 1,
        'comment': 'Коригування',
        'header': <String, Object?>{},
        'tables': {
          'entries': [
            {'dr': '361', 'drSub1': null, 'amount': '100.00'},
            {'dr': '301', 'drSub1': null, 'amount': '50.00'},
          ],
        },
        'totals': <String, Object?>{},
      })
      ..on('doc.recalculate', (p) => p['doc'])
      ..on(
        'doc.list',
        (p) => {
          'items': [
            {
              'id': invoiceId,
              'type': 'trade.sales_invoice',
              'typeLabel': 'Реалізація товарів і послуг',
              'number': 'РН-000012',
              'date': '2026-03-15',
              'status': 'POSTED',
              'total': '1440.00',
            },
          ],
          'total': 1,
        },
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$paymentId');
    final form = app.documentForm;
    final entries = form.table('entries');

    // 361 has subconto «counterparty»: F4 opens the counterparty picker.
    await entries.select(0, 'Дт');
    await entries.keys.arrowRight();
    await entries.openPicker();
    expect(app.screen.picker.title, 'Вибір: Контрагенти');
    await app.screen.picker.chooseSelected();
    expect(entries.cell(0, 'Аналітика Дт 1').text, 'ТОВ «Альфа»');
    final row = asJsonMap(
      asJsonList(
        asJsonMap(
          asJsonMap(rpc.lastParams('doc.recalculate')['doc'])['tables'],
        )['entries'],
      ).first,
    );
    expect(row['drSub1'], alphaId);

    // 301 has no subconto: the cell is locked.
    await entries.keys.arrowDown();
    await entries.openPicker();
    expect(app.screen.picker, isNotShown);
    expect(app.screen, hidesTextContaining('Вибір:'));

    // Header reference to a document type opens the document journal picker.
    await form.field('source').chooseButton.tap();
    expect(app.screen.picker.title, 'Вибір: Реалізації товарів і послуг');
    expect(rpc.lastParams('doc.list')['types'], ['trade.sales_invoice']);
    await app.screen.picker.chooseSelected();
    expect(
      form.field('source').text,
      'Реалізація товарів і послуг РН-000012 від 15.03.2026',
    );
  });
}

/// A manual operation: GL lines with subconto columns whose type depends on the
/// account, and a header reference to a base document.
final _manualOperationMeta = <String, Object?>{
  'code': 'manual_operation',
  'label': 'Ручна операція',
  'labelPlural': 'Ручні операції',
  'module': 'engine',
  'fields': [
    {
      'name': 'source',
      'label': 'Документ-підстава',
      'kind': 'REF',
      'refType': 'trade.sales_invoice',
    },
  ],
  'tables': [
    {
      'name': 'entries',
      'label': 'Проводки',
      'fields': [
        {'name': 'dr', 'label': 'Дт', 'kind': 'ACCOUNT', 'required': true},
        {
          'name': 'drSub1',
          'label': 'Аналітика Дт 1',
          'kind': 'REF',
          'subcontoOf': {'accountField': 'dr', 'index': 1},
        },
        {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT'},
      ],
    },
  ],
  'basedOn': <String>[],
  'postable': true,
};
