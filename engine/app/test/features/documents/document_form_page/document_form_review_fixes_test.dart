import 'package:flutter/services.dart';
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
    final doc = recalcInvoice(asJsonMap(p['doc']));
    return {
      ...doc,
      'version': ((doc['version'] as int?) ?? 0) + 1,
      'status': p['post'] == true ? 'POSTED' : 'DRAFT',
    };
  });

Future<DocumentFormHarness> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  String id = invoiceId,
}) async {
  final app = await pumpApp(tester, rpc, location: '/documents/$id');
  return app.harness(DocumentFormHarness.kind);
}

/// Starts typing «7» over the quantity cell (2,000) without committing.
Future<void> _typeQty(DocumentFormHarness form) async {
  final goods = form.table('goods');
  expect(goods.cell(0, 'Кількість').text, '2,000');
  await goods.select(0, 'Кількість');
  await goods.keys.press(LogicalKeyboardKey.digit7);
  expect(goods.editor, isShown);
}

/// The text of the quantity / amount cell of the only row.
String _qty(DocumentFormHarness form) =>
    form.table('goods').cell(0, 'Кількість').text;
String _amount(DocumentFormHarness form) =>
    form.table('goods').cell(0, 'Сума').text;

String _savedQty(FakeRpc rpc) {
  final doc = asJsonMap(rpc.lastParams('doc.save')['doc']);
  final goods = asJsonList(asJsonMap(doc['tables'])['goods']);
  return asJsonMap(goods.single)['qty'].toString();
}

void main() {
  group('an open grid cell edit is committed before form actions', () {
    testWidgets('Ctrl+S saves the value being typed', (tester) async {
      final rpc = _rpc();
      final form = await _open(tester, rpc);
      await _typeQty(form);
      await form.save();

      expect(rpc.count('doc.save'), 1);
      expect(_savedQty(rpc), '7.000');
      expect(rpc.lastParams('doc.save')['post'], isFalse);
      expect(form.table('goods').editor, isNotShown);
      // 7 × 600.0000 = 4 200.00; VAT 20 % = 840.00; total 5 040.00.
      expect(_amount(form), '4 200,00');
      expect(form.total('total'), '5 040,00');
      expect(form.screen, hidesText('Реалізація товарів і послуг *'));
      expect(form.isDirty, isFalse);
    });

    testWidgets('a click on «Провести» posts the value being typed', (
      tester,
    ) async {
      final rpc = _rpc();
      final form = await _open(tester, rpc);
      await _typeQty(form);
      await form.postButton.tap();

      expect(rpc.count('doc.save'), 1);
      expect(rpc.lastParams('doc.save')['post'], isTrue);
      expect(_savedQty(rpc), '7.000');
      expect(form.table('goods').editor, isNotShown);
    });

    testWidgets('«Записати» of the menu of «Провести ▾» saves the value '
        'being typed', (tester) async {
      final rpc = _rpc();
      final form = await _open(tester, rpc);
      await _typeQty(form);
      await form.saveFromMenu();
      expect(_savedQty(rpc), '7.000');
    });

    testWidgets('Ctrl+Enter posts the value being typed', (tester) async {
      final rpc = _rpc();
      final form = await _open(tester, rpc);
      await _typeQty(form);
      await form.post();
      expect(rpc.lastParams('doc.save')['post'], isTrue);
      expect(_savedQty(rpc), '7.000');
    });

    testWidgets('an invalid value stops Ctrl+S and keeps the editor open', (
      tester,
    ) async {
      final rpc = _rpc();
      final form = await _open(tester, rpc);
      await _typeQty(form);
      await form.table('goods').editor.enterText('7,,5');
      await form.save();
      expect(rpc.count('doc.save'), 0);
      expect(form.table('goods').editor, isShown);

      // Esc cancels the edit; the saved value stays the old one.
      await form.table('goods').cancelEdit();
      await form.save();
      expect(_savedQty(rpc), '2.000');
    });

    testWidgets('closing commits the edit first, so the form asks to keep it', (
      tester,
    ) async {
      final rpc = _rpc();
      final form = await _open(tester, rpc);
      await _typeQty(form);
      expect(form.backButton.tooltip, 'Назад (Esc)');
      await form.backButton.tap();
      expect(form.leaveDialog.title, 'Закрити документ?');
      expect(form.leaveDialog.stayButton.label, 'Продовжити редагування');
      await form.leaveDialog.stay();
      expect(_amount(form), '4 200,00');
    });
  });

  group('totals footer', () {
    testWidgets('prices including VAT: «У т. ч. ПДВ» and «Всього», no '
        '«Сума без ПДВ»', (tester) async {
      // 2 × 600.0000 with VAT included: 1 200.00 gross, VAT 1 200 / 6 = 200.00.
      final included = {
        ...invoiceJson(),
        'header': {
          ...asJsonMap(invoiceJson()['header']),
          'vatMode': 'INCLUDED',
        },
        'totals': {'amount': '1200.00', 'vat': '200.00', 'total': '1200.00'},
      };
      final rpc = _rpc()..onValue('doc.get', included);
      final form = await _open(tester, rpc);
      expect(form.screen, hidesText('Сума без ПДВ'));
      expect(form.hasTotal('amount'), isFalse);
      expect(form.totalLabel('vat'), 'У т. ч. ПДВ');
      expect(form.total('vat'), '200,00');
      expect(form.total('total'), '1 200,00');
    });

    testWidgets('an organization that is not a VAT payer: no VAT columns '
        'and no VAT in the totals line', (tester) async {
      // The server's metadata: the VAT columns are shown while the header
      // `orgVatPayer` is "" or true (ПКУ ст. 180, 183).
      const vatColumn = {
        'field': 'orgVatPayer',
        'in': ['', 'true'],
      };
      final meta = {
        ...salesInvoiceMeta,
        'fields': [
          ...asJsonList(salesInvoiceMeta['fields']),
          {
            'name': 'orgVatPayer',
            'label': 'Організація — платник ПДВ',
            'kind': 'BOOL',
            'hidden': true,
          },
        ],
        'tables': [
          {
            'name': 'goods',
            'label': 'Товари',
            'fields': [
              {
                'name': 'item',
                'label': 'Номенклатура',
                'kind': 'REF',
                'refType': 'item',
                'required': true,
              },
              {'name': 'qty', 'label': 'Кількість', 'kind': 'QTY'},
              {'name': 'price', 'label': 'Ціна', 'kind': 'PRICE'},
              {
                'name': 'amount',
                'label': 'Сума',
                'kind': 'AMOUNT',
                'readOnly': true,
              },
              {
                'name': 'vatRate',
                'label': 'Ставка ПДВ',
                'kind': 'STRING',
                'visibleWhen': vatColumn,
              },
              {
                'name': 'vat',
                'label': 'ПДВ',
                'kind': 'AMOUNT',
                'readOnly': true,
                'visibleWhen': vatColumn,
              },
              {
                'name': 'total',
                'label': 'Всього з ПДВ',
                'kind': 'AMOUNT',
                'readOnly': true,
                'visibleWhen': vatColumn,
              },
            ],
          },
        ],
      };
      JsonMap docOf({required bool payer}) {
        final base = invoiceJson();
        return {
          ...base,
          'header': {
            ...asJsonMap(base['header']),
            'vatMode': payer ? 'ON_TOP' : 'NONE',
            'orgVatPayer': payer,
          },
          'tables': {
            'goods': [
              {
                ...asJsonMap(asJsonList(asJsonMap(base['tables'])['goods'])[0]),
                'amount': '1200.00',
                'vatRate': payer ? '20' : 'none',
                'vat': payer ? '240.00' : '0.00',
                'total': payer ? '1440.00' : '1200.00',
              },
            ],
          },
          // 2 × 600.0000 = 1 200.00; «Без ПДВ» for the non-payer.
          'totals': payer
              ? {'amount': '1200.00', 'vat': '240.00', 'total': '1440.00'}
              : {'amount': '1200.00', 'vat': '0.00', 'total': '1200.00'},
        };
      }

      final rpc = _rpc()
        ..onValue('meta.documentTypes', [meta, ...documentTypes.skip(1)])
        ..onValue('doc.get', docOf(payer: false));
      final form = await _open(tester, rpc);
      expect(form.screen, showsText('Кількість'));
      expect(form.screen, hidesText('Ставка ПДВ'));
      expect(form.screen, hidesText('Всього з ПДВ'));
      expect(form.hasTotal('vat'), isFalse);
      expect(form.hasTotal('amount'), isFalse);
      expect(form.screen, hidesText('Сума без ПДВ'));
      expect(form.totalLabel('total'), 'Усього');
      expect(form.total('total'), '1 200,00');
    });

    testWidgets('a VAT payer keeps the VAT columns and figures', (
      tester,
    ) async {
      final rpc = _rpc();
      final form = await _open(tester, rpc);
      // 2 × 600.0000 = 1 200.00 + 20 % = 240.00 → 1 440.00.
      expect(form.total('vat'), '240,00');
      expect(form.totalLabel('amount'), 'Сума без ПДВ');
    });

    testWidgets('payroll totals have Ukrainian labels', (tester) async {
      final accrualMeta = <String, Object?>{
        'code': 'payroll.accrual',
        'label': 'Нарахування зарплати',
        'labelPlural': 'Нарахування зарплати',
        'module': 'payroll',
        'fields': <Object?>[],
        'tables': <Object?>[],
        'postable': true,
        'totalLabels': [
          {'key': 'accrued', 'label': 'Нараховано'},
          {'key': 'militaryLevy', 'label': 'Військовий збір'},
          {'key': 'toPay', 'label': 'До виплати'},
          {'key': 'total', 'label': 'Усього', 'duplicates': 'accrued'},
        ],
      };
      final rpc = standardRpc()
        ..onValue('meta.documentTypes', [...documentTypes, accrualMeta])
        ..onValue('doc.get', {
          'id': paymentId,
          'type': 'payroll.accrual',
          'org': orgId,
          'number': 'НЗ-000012',
          'date': '2026-03-31',
          'status': 'POSTED',
          'version': 2,
          'header': <String, Object?>{},
          'tables': <String, Object?>{},
          'totals': {
            'total': '86000.00',
            'accrued': '86000.00',
            'militaryLevy': '4300.00',
            'toPay': '66220.00',
          },
        });
      final form = await _open(tester, rpc, id: paymentId);
      expect(form.screen, showsText('Нараховано'));
      expect(form.screen, showsText('Військовий збір'));
      expect(form.screen, showsText('До виплати'));
      expect(form.screen, hidesText('militaryLevy'));
      expect(form.screen, hidesText('toPay'));
      // «Всього» would only repeat «Нараховано».
      expect(form.hasTotal('total'), isFalse);
    });
  });

  group('locked period', () {
    const reason =
        'Період закрито (дата заборони змін 31.03.2026): документ доступний '
        'лише для перегляду';

    /// The state that the server gives a document of a closed period (backend
    /// `field_states.rs`, `actions.rs`): the whole form and its table parts are
    /// read-only with the reason, and the commands that change the document are
    /// unavailable with the same text.
    JsonMap locked(JsonMap doc) => {
      ...doc,
      'fieldStates': {
        '': {'readOnly': true, 'hint': reason},
        'goods': {'readOnly': true, 'hint': reason},
      },
      'availableActions': [
        for (final id in ['edit', 'post', 'unpost', 'markDeletion'])
          {'id': id, 'enabled': false, 'reason': reason},
        {'id': 'copy', 'enabled': true},
      ],
    };

    testWidgets('a document dated within the lock opens read-only', (
      tester,
    ) async {
      final rpc = _rpc(status: 'POSTED')
        ..onValue('doc.get', locked(invoiceJson(status: 'POSTED')));
      final form = await _open(tester, rpc);
      expect(form.lockedNote, isShown);
      expect(form.lockedNote.message, reason);
      // The strip says why: «Записати», «Провести» and «Скасувати проведення»,
      // unavailable for that reason, are not shown as buttons.
      expect(form.hasMainButton, isFalse);
      expect(form.toolbarLabels, isNot(contains('Скасувати проведення')));
      expect(form.addRowButton, isNotShown);
      expect(form.field('counterparty').isReadOnly, isTrue);

      // Typing into a cell does not start editing; Ctrl+S / Ctrl+Enter do
      // nothing.
      final goods = form.table('goods');
      // The read view: a quantity without the zeros that say nothing.
      expect(goods.cell(0, 'Кількість').text, '2');
      await goods.select(0, 'Кількість');
      await goods.keys.press(LogicalKeyboardKey.digit7);
      expect(form.table('goods').editor, isNotShown);
      await form.save();
      await form.post();
      expect(rpc.count('doc.save'), 0);
      expect(form, isShown);

      // The deletion mark is not offered either.
      final menu = await form.openMore();
      final mark = menu.item(const Key('doc-mark-deleted'));
      expect(mark, isShown);
      expect(mark.isEnabled, isFalse);
    });

    testWidgets('a document after the lock date stays editable', (
      tester,
    ) async {
      final rpc = _rpc()
        ..onValue('period.lock.get', {'org': orgId, 'lockDate': '2026-03-14'});
      final form = await _open(tester, rpc);
      expect(form.lockedNote, isNotShown);
      expect(form.postButton.isEnabled, isTrue);
      expect((await form.mainEntry('edit')).isEnabled, isTrue);
    });

    testWidgets('closing the month while the form is open locks it', (
      tester,
    ) async {
      var closed = false;
      final rpc = _rpc()
        ..on('doc.get', (_) => closed ? locked(invoiceJson()) : invoiceJson());
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.harness(DocumentFormHarness.kind);
      expect(form.mainButton.isEnabled, isTrue);
      closed = true;
      app.feed.push({'entity': 'PERIOD', 'id': orgId, 'action': 'CHANGED'});
      await form.settle();
      expect(form.lockedNote, isShown);
      expect(form.hasMainButton, isFalse);
    });
  });

  group('changes made elsewhere', () {
    JsonMap push(String id) => {
      'entity': 'DOCUMENT',
      'id': id,
      'action': 'SAVED',
    };

    testWidgets('a clean form reloads silently on a change in the poll', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.harness(DocumentFormHarness.kind);
      final gets = rpc.count('doc.get');
      rpc.onValue('doc.get', {...invoiceJson(qty: '5.000'), 'version': 4});
      app.feed.push(push(invoiceId));
      await form.settle();
      expect(rpc.count('doc.get'), gets + 1);
      expect(_qty(form), '5,000');
      expect(form.staleNote, isNotShown);
    });

    testWidgets('notifications of its own save (same version) are ignored', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.harness(DocumentFormHarness.kind);
      await _typeQty(form);
      await form.save();
      // The server now holds version 4 with qty 7, the same as the form shows.
      rpc.onValue('doc.get', {...invoiceJson(qty: '7.000'), 'version': 4});
      app.feed.push(push(invoiceId));
      await form.settle();
      expect(form.staleNote, isNotShown);
      expect(_qty(form), '7,000');
    });

    testWidgets(
      'a dirty form keeps the edits and offers «Оновити» when the server has a '
      'newer version',
      (tester) async {
        final rpc = _rpc();
        final app = await pumpApp(
          tester,
          rpc,
          location: '/documents/$invoiceId',
        );
        final form = app.harness(DocumentFormHarness.kind);
        await _typeQty(form);
        await form.table('goods').enter();
        rpc.onValue('doc.get', {...invoiceJson(qty: '5.000'), 'version': 4});
        app.feed.push(push(invoiceId));
        await form.settle();
        expect(form.staleNote, isShown);
        expect(form.screen, showsTextContaining('Документ змінено на сервері'));
        expect(form.staleNote.message, contains('Документ змінено на сервері'));
        expect(_qty(form), '7,000'); // the edit is kept

        await form.reloadButton.tap();
        expect(_qty(form), '5,000');
        expect(form.staleNote, isNotShown);
        expect(form.screen, hidesText('Реалізація товарів і послуг *'));
        expect(form.isDirty, isFalse);
      },
    );

    testWidgets('a version conflict (1005) on save offers «Оновити»', (
      tester,
    ) async {
      const conflict = RpcException(
        code: RpcErrorCode.conflict,
        message:
            'Документ змінено в іншому вікні або іншим користувачем (версія '
            'в базі 4, у формі 3). Оновіть документ і повторіть зміни.',
      );
      final rpc = _rpc()..onError('doc.save', conflict);
      final form = await _open(tester, rpc);
      await _typeQty(form);
      await form.save();
      // The conflict dialog comes first; «Повернутися
      // до форми» keeps the changes and the strip with «Оновити».
      expect(form.conflictDialog, isShown);
      await form.conflictDialog.dismiss();
      expect(form.conflictDialog, isNotShown);
      expect(form.staleNote, isShown);
      expect(form.screen, showsTextContaining('версія в базі 4'));
      // The server's 1005 text is complete, so nothing is appended to it.
      expect(
        form.screen,
        hidesTextContaining('Оновлення покаже актуальну версію'),
      );

      rpc.onValue('doc.get', {...invoiceJson(qty: '5.000'), 'version': 4});
      await form.reloadButton.tap();
      expect(_qty(form), '5,000');
      expect(form.staleNote, isNotShown);
    });
  });
}
