// Tests the M.E.Doc dialogs on their own: entering a tax invoice's ЄРПН state
// from the receipt (`vat.erpn.record`; the deadlines of п. 201.10 ПКУ run to
// its date), the ZIP of a month for import into M.E.Doc
// (`regforms.documents.export`) and the import of suppliers' XML
// (`vat.incomingInvoice.import`).
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/validation/form_validation.dart';
import 'package:oblik/features/vat/medoc_dialogs/medoc_dialogs.dart';
import 'package:oblik/features/vat/vat_api.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/features/vat/vat_models.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import 'medoc_dialogs_harness.dart';

ScreenHarness _screen(WidgetTester tester) => ScreenHarness(tester);

const _entry = TaxInvoiceEntry(
  docId: 'ti-1',
  number: '2',
  date: '2026-10-20',
  counterparty: 'ТОВ «Покупець»',
  status: VatErpnStatus.notSubmitted,
  rawStatus: 'NOT_SUBMITTED',
  external: true,
);

void main() {
  testWidgets('the state from M.E.Doc: the number and the date of the '
      'receipt go to vat.erpn.record, its 1001 stands under the field', (
    tester,
  ) async {
    final rpc = FakeRpc();
    var calls = 0;
    rpc.on('vat.erpn.record', (p) {
      calls++;
      if (calls == 1) {
        throw clientValidationError(const [
          FieldMessage(
            field: 'regNumber',
            message: 'Реєстраційний номер у ЄРПН складається лише з цифр',
          ),
        ]);
      }
      return {
        'docId': 'ti-1',
        'status': 'REGISTERED',
        'statusLabel': 'Зареєстровано',
        'deadline': '2026-11-18',
        'daysLate': 2,
        'penalty': '2.00',
        'regNumber': p['regNumber'],
        'registeredAt': p['date'],
        'warnings': <Object?>[],
      };
    });
    final answer = await openDialog<ErpnSubmitResult>(
      tester,
      (c) => showErpnRecordDialog(
        c,
        api: VatApi(rpc),
        entry: _entry,
        today: '2026-11-20',
      ),
      rpc: rpc,
    );
    final dialog = _screen(tester).erpnRecordDialog;
    expect(dialog.title, 'Стан ПН 2 у ЄРПН (дані M.E.Doc)');
    expect(dialog.field('date').value, '2026-11-20');

    await dialog.field('regNumber').enterText('91234A');
    await dialog.submit();
    expect(answer.closed, isFalse);
    expect(
      dialog.field('regNumber').errorText,
      'Реєстраційний номер у ЄРПН складається лише з цифр',
    );

    await dialog.field('regNumber').enterText('9123456790');
    await dialog.submit();
    expect(answer.value?.status, VatErpnStatus.registered);
    expect(answer.value?.daysLate, 2);
    final sent = rpc.calls.lastWhere((c) => c.method == 'vat.erpn.record');
    expect(sent.params, {
      'id': 'ti-1',
      'date': '2026-11-20',
      'status': 'REGISTERED',
      'regNumber': '9123456790',
    });
  });

  testWidgets('a registered document opens with what is recorded: the date '
      'of the receipt, not the date of the document', (tester) async {
    final rpc = FakeRpc();
    rpc.on(
      'vat.erpn.record',
      (p) => {
        'docId': 'rk-1',
        'status': p['status'],
        'statusLabel': 'Зареєстровано',
        'regNumber': p['regNumber'],
        'registeredAt': p['date'],
        'warnings': <Object?>[],
      },
    );
    const registered = TaxInvoiceEntry(
      docId: 'rk-1',
      number: 'РК-000001',
      date: '2026-12-16',
      counterparty: 'ТОВ «Сигма Логістик»',
      status: VatErpnStatus.registered,
      rawStatus: 'REGISTERED',
      regNumber: '9312045509',
      registeredAt: '2026-12-19',
    );
    await openDialog<ErpnSubmitResult>(
      tester,
      (c) => showErpnRecordDialog(
        c,
        api: VatApi(rpc),
        entry: registered,
        today: '2026-12-31',
      ),
      rpc: rpc,
    );
    final dialog = _screen(tester).erpnRecordDialog;
    expect(dialog.field('regNumber').value, '9312045509');
    expect(dialog.field('date').value, '2026-12-19');

    // «Записати» to correct the number keeps the date of the receipt
    await dialog.field('regNumber').enterText('9312045510');
    await dialog.submit();
    final sent = rpc.calls.lastWhere((c) => c.method == 'vat.erpn.record');
    expect(sent.params['date'], '2026-12-19');
    expect(sent.params['regNumber'], '9312045510');
  });

  testWidgets('the ZIP for M.E.Doc: the scope goes to the server, the result '
      'lists every document and saves the ZIP', (tester) async {
    final rpc = FakeRpc()
      ..on(
        'regforms.documents.export',
        (p) => {
          'rows': [
            {
              'docId': 'a',
              'typeLabel': 'Податкова накладна',
              'number': '1',
              'date': '2026-10-05',
              'outcome': 'ALREADY_EXPORTED',
              'outcomeLabel': 'Уже вивантажено раніше',
              'fileName': 'f1.xml',
            },
            {
              'docId': 'b',
              'typeLabel': 'Податкова накладна',
              'number': '2',
              'date': '2026-10-12',
              'outcome': 'EXPORTED',
              'outcomeLabel': 'Вивантажено',
              'fileName': 'f2.xml',
            },
          ],
          'message': 'У ZIP 1 файл(ів), вивантажено зараз — 1',
          'download': {
            'fileName': 'J1201016_2026-10.zip',
            'contentType': 'application/zip',
            'base64': 'UEsDBA==',
          },
        },
      );
    final answer = await openDialog<MedocExportResult>(
      tester,
      (c) => showMedocExportDialog(
        c,
        api: VatApi(rpc),
        org: 'org-1',
        period: '2026-10',
        periodLabel: 'жовтень 2026',
      ),
      rpc: rpc,
    );
    final dialog = _screen(tester).medocExportDialog;
    expect(dialog.title, 'ПН і РК за жовтень 2026 для M.E.Doc (ZIP)');
    await dialog.field('scope').choose('Усі проведені');
    await dialog.submit();
    final sent = rpc.calls.lastWhere(
      (c) => c.method == 'regforms.documents.export',
    );
    expect(sent.params, {'org': 'org-1', 'period': '2026-10', 'scope': 'ALL'});
    final result = answer.value!;
    expect(result.rows.length, 2);

    var saved = 0;
    final shown = await openDialog<void>(
      tester,
      (c) => showMedocExportResultDialog(
        c,
        result: result,
        onSave: () async => saved++,
      ),
    );
    final view = _screen(tester).medocExportResult;
    expect(view, showsText('У ZIP 1 файл(ів), вивантажено зараз — 1'));
    expect(view.rows.rowCount, 2);
    expect(view.rows.cell(0, 'Результат'), 'Уже вивантажено раніше');
    expect(view.rows.cell(1, 'Файл / примітка'), 'f2.xml');
    await view.saveButton.tap();
    expect(saved, 1);
    expect(shown.closed, isTrue);
  });

  testWidgets('the import of the XML of suppliers: the options go with the '
      'files to the check, the check shows what the import does, '
      '«Імпортувати» sends the same request and shows what was created', (
    tester,
  ) async {
    final rpc = FakeRpc()
      ..on(
        'vat.incomingInvoice.check',
        (p) => {
          'rows': [
            {
              'file': 'pn-15.xml',
              'number': '15',
              'date': '2026-10-15',
              'seller': 'ТОВ «Приклад Трейд»',
              'sellerIpn': '123456789012',
              r'counterparty$': 'ТОВ «Приклад Трейд»',
              'total': '2040.00',
              'outcome': 'READY',
              'outcomeLabel': 'Буде створено',
              r'purchase$': 'Надходження №1 від 15.10.2026',
            },
            {
              'file': 'decl.xml',
              'form': 'J0200126',
              'outcome': 'ERROR',
              'outcomeLabel': 'Помилка',
              'message': 'Файл містить форму J0200126',
            },
          ],
          'ready': 1,
          'existing': 0,
          'pending': 0,
          'errors': 1,
          'message': 'Буде створено: 1, уже є: 0, помилки: 1',
        },
      )
      ..on(
        'vat.incomingInvoice.import',
        (p) => {
          'documents': [
            {
              'id': 'd-1',
              'type': 'vat.incoming_tax_invoice',
              'kind': 'INVOICE',
              'number': 'ВПН-000001',
              'date': '2026-10-17',
              'posted': true,
              'supplierNumber': '15',
              'supplierDate': '2026-10-15',
              'counterparty': 'cp-1',
              r'counterparty$': 'ТОВ «Приклад Трейд»',
              'total': '2040.00',
              'vat': '340.00',
              'state': {
                'code': 'CONFIRMED',
                'label': 'Підтверджена обліковими даними',
              },
              // Server notices are objects with a code from the catalogue; a
              // warning about the form keeps its own field.
              'warnings': [
                {
                  'field': 'lines[0].vat',
                  'message': 'Суми документа відрізняються від сум файлу',
                  'code': 'vat.import_sums_differ',
                },
              ],
            },
          ],
          'counterparties': <Object?>[],
          'created': 1,
          'existing': 0,
          'pending': 0,
          'errors': 1,
          'problems': [
            {
              'field': '',
              'message': 'decl.xml: не податкова накладна',
              'code': 'vat.import_file_failed',
            },
          ],
          'message': 'Створено: 1, уже є: 0, помилки: 1',
        },
      );
    final api = VatApi(rpc);
    final checked = await openDialog<IncomingChecked>(
      tester,
      (c) => showIncomingImportDialog(
        c,
        api: api,
        org: 'org-1',
        files: [
          (name: 'pn-15.xml', bytes: Uint8List.fromList([60, 63])),
          (name: 'decl.xml', bytes: Uint8List.fromList([60])),
        ],
      ),
      rpc: rpc,
    );
    final dialog = _screen(tester).incomingImportDialog;
    expect(dialog.title, 'Імпорт вхідних ПН і РК: 2 файли');
    await dialog.field('registrationDate').commitText('17.10.2026');
    await dialog.submit();
    final sent = rpc.calls
        .lastWhere((c) => c.method == 'vat.incomingInvoice.check')
        .params;
    expect(sent['registrationDate'], '2026-10-17');
    expect(sent['createCounterparties'], false);
    expect(sent['post'], true);
    expect(sent['files'], [
      {'fileName': 'pn-15.xml', 'base64': 'PD8='},
      {'fileName': 'decl.xml', 'base64': 'PA=='},
    ]);
    expect(
      rpc.calls.where((c) => c.method == 'vat.incomingInvoice.import'),
      isEmpty,
    );

    final imported = await openDialog<IncomingImportResult>(
      tester,
      (c) => showIncomingCheckDialog(
        c,
        api: api,
        org: 'org-1',
        checked: checked.value!,
      ),
      rpc: rpc,
    );
    final check = _screen(tester).incomingCheck;
    expect(check, showsText('Буде створено: 1, уже є: 0, помилки: 1'));
    expect(check.rows.cell(0, 'Документ'), '№ 15 від 15.10.2026');
    expect(check.rows.cell(0, 'Результат'), 'Буде створено');
    expect(
      check.rows.cell(0, 'Примітка'),
      'Підстава: Надходження №1 від 15.10.2026',
    );
    expect(check.rows.cell(1, 'Результат'), 'Помилка');
    await check.importButton.tap();
    expect(
      rpc.calls
          .lastWhere((c) => c.method == 'vat.incomingInvoice.import')
          .params,
      sent,
    );
    expect(imported.closed, isTrue);

    await openDialog<void>(
      tester,
      (c) => showIncomingImportResultDialog(c, result: imported.value!),
    );
    final view = _screen(tester).incomingImportResult;
    expect(view, showsText('Створено: 1, уже є: 0, помилки: 1'));
    expect(
      view.rows.cell(0, 'Документ'),
      'ПН № 15 від 15.10.2026 → ВПН-000001',
    );
    expect(view.rows.cell(0, 'Постачальник'), 'ТОВ «Приклад Трейд»');
    expect(
      view.rows.cell(0, 'Примітка'),
      'Підтверджена обліковими даними. '
      'Суми документа відрізняються від сум файлу.',
    );
    // The file errors are catalogue notices, shown in full.
    final problems = view.first(ServerNoticesHarness.kind);
    expect(problems.codes, ['vat.import_file_failed']);
    expect(problems.messages, ['decl.xml: не податкова накладна']);
  });

  testWidgets('a check without documents to create offers no import', (
    tester,
  ) async {
    final rpc = FakeRpc();
    await openDialog<IncomingImportResult>(
      tester,
      (c) => showIncomingCheckDialog(
        c,
        api: VatApi(rpc),
        org: 'org-1',
        checked: (
          request: const IncomingImportRequest(files: []),
          result: IncomingCheckResult.fromJson({
            'rows': [
              {
                'file': 'pn-15.xml',
                'number': '15',
                'date': '2026-10-15',
                'outcome': 'NEEDS_DATE',
                'outcomeLabel': 'Немає дати реєстрації',
                'message': 'Введіть дату з квитанції',
              },
            ],
            'ready': 0,
            'message': 'Буде створено: 0, уже є: 0, чекають контрагента чи дати: 1, помилки: 0',
          }),
        ),
      ),
      rpc: rpc,
    );
    final check = _screen(tester).incomingCheck;
    expect(check.rows.cell(0, 'Результат'), 'Немає дати реєстрації');
    expect(check.importButton.exists, isFalse);
  });

  IncomingChecked oneReady() => (
    request: const IncomingImportRequest(files: []),
    result: IncomingCheckResult.fromJson({
      'rows': [
        {
          'file': 'pn-15.xml',
          'number': '15',
          'date': '2026-10-15',
          'outcome': 'WILL_CREATE',
          'outcomeLabel': 'Буде створено',
        },
      ],
      'ready': 1,
      'message': 'Буде створено: 1, уже є: 0, помилки: 0',
    }),
  );

  testWidgets('Ctrl+Enter imports what the check showed', (tester) async {
    final rpc = FakeRpc()
      ..on(
        'vat.incomingInvoice.import',
        (p) => {'documents': <Object?>[], 'message': 'Створено: 0'},
      );
    final imported = await openDialog<IncomingImportResult>(
      tester,
      (c) => showIncomingCheckDialog(
        c,
        api: VatApi(rpc),
        org: 'org-1',
        checked: oneReady(),
      ),
      rpc: rpc,
    );
    final IncomingCheckDialogHarness check = _screen(tester).incomingCheck;
    expect(check.importButton.exists, isTrue);
    await check.keys.submit();
    expect(
      rpc.calls.where((c) => c.method == 'vat.incomingInvoice.import'),
      hasLength(1),
    );
    expect(imported.closed, isTrue);
  });

  testWidgets('Enter on the focused «Імпортувати» imports once', (
    tester,
  ) async {
    final rpc = FakeRpc()
      ..on(
        'vat.incomingInvoice.import',
        (p) => {'documents': <Object?>[], 'message': 'Створено: 0'},
      );
    final imported = await openDialog<IncomingImportResult>(
      tester,
      (c) => showIncomingCheckDialog(
        c,
        api: VatApi(rpc),
        org: 'org-1',
        checked: oneReady(),
      ),
      rpc: rpc,
    );
    // No field in the dialog: the main button has the focus (AppDialog,
    // «Keyboard»), so a plain Enter imports.
    await _screen(tester).incomingCheck.keys.enter();
    expect(
      rpc.calls.where((c) => c.method == 'vat.incomingInvoice.import'),
      hasLength(1),
    );
    expect(imported.closed, isTrue);
  });

  testWidgets('a failed import keeps the rows of the check under its error', (
    tester,
  ) async {
    final rpc = FakeRpc()
      ..onError(
        'vat.incomingInvoice.import',
        const RpcException(
          code: RpcErrorCode.periodLocked,
          message: 'Період до 31.10.2026 закрито',
        ),
      );
    final imported = await openDialog<IncomingImportResult>(
      tester,
      (c) => showIncomingCheckDialog(
        c,
        api: VatApi(rpc),
        org: 'org-1',
        checked: oneReady(),
      ),
      rpc: rpc,
    );
    final check = _screen(tester).incomingCheck;
    await check.importButton.tap();
    expect(imported.closed, isFalse);
    expect(check.banner.message, contains('Період до 31.10.2026 закрито'));
    expect(check.rows.cell(0, 'Результат'), 'Буде створено');
  });
}
