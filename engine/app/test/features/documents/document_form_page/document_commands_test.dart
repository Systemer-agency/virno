// Module form commands (`DocumentTypeMeta.commands`): «Заповнити за
// обліковими залишками» of an inventory count.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'document_header_harness.dart';

const _countId = '01900000-0000-7000-8000-0000000c0001';
const _warehouseId = '01900000-0000-7000-8000-0000000c00a1';
const _sugarId = '01900000-0000-7000-8000-0000000c00b1';
const _saltId = '01900000-0000-7000-8000-0000000c00b2';
const _fill = 'inventory.count.fill';

final JsonMap _countMeta = {
  'code': 'inventory.count',
  'label': 'Інвентаризація товарів',
  'labelPlural': 'Інвентаризації товарів',
  'module': 'inventory',
  'fields': [
    {
      'name': 'warehouse',
      'label': 'Склад',
      'kind': 'REF',
      'refType': 'warehouse',
      'required': true,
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
        {
          'name': 'bookQty',
          'label': 'Кількість за обліком',
          'kind': 'QTY',
          'readOnly': true,
        },
        {
          'name': 'actualQty',
          'label': 'Кількість фактична',
          'kind': 'QTY',
          'required': true,
        },
      ],
    },
  ],
  'basedOn': <String>[],
  'postable': false,
  'commands': [
    {
      'method': 'inventory.count.fill',
      'label': 'Заповнити за обліковими залишками',
      'hint': 'Додає всі товари з обліковим залишком на складі',
      'needs': ['warehouse'],
    },
  ],
};

/// `availableActions` of the inventory count: the server rejects the command
/// while the warehouse is blank (backend `actions.rs`, `needs`).
List<JsonMap> _actions({required bool withWarehouse}) => [
  {
    'id': _fill,
    'enabled': withWarehouse,
    'reason': withWarehouse ? null : 'Заповніть поля: Склад',
  },
];

JsonMap _count({bool withWarehouse = true, List<JsonMap> goods = const []}) => {
  'id': _countId,
  'type': 'inventory.count',
  'org': orgId,
  'number': 'ІН-000001',
  'date': '2026-03-15',
  'seq': 7,
  'status': 'DRAFT',
  'deletionMark': false,
  'version': 1,
  'basedOn': null,
  'comment': '',
  'header': {
    if (withWarehouse) 'warehouse': _warehouseId,
    if (withWarehouse) 'warehouse\$': 'Основний склад',
  },
  'tables': {'goods': goods},
  'totals': <String, Object?>{},
  'availableActions': _actions(withWarehouse: withWarehouse),
};

/// The server's response to `inventory.count.fill`: every item with a book
/// balance, the counted quantity equal to the book quantity.
JsonMap _filled(JsonMap doc) => {
  ...doc,
  'tables': {
    'goods': [
      {
        'item': _saltId,
        'item\$': 'Сіль',
        'bookQty': '20.000',
        'actualQty': '20.000',
      },
      {
        'item': _sugarId,
        'item\$': 'Цукор',
        'bookQty': '17.000',
        'actualQty': '17.000',
      },
    ],
  },
};

// Commands with parameters: «Заповнити» of the staffing table asks for
// «Джерело»; «Зміна окладів» asks whom and how, and shows «Підрозділ» only for
// the scope «підрозділ».
const _scheduleId = '01900000-0000-7000-8000-0000000c0002';
const _scheduleFill = 'hr.staffSchedule.fill';

final JsonMap _sourceParam = {
  'name': 'source',
  'label': 'Джерело',
  'kind': 'ENUM',
  'required': true,
  'default': 'EMPLOYEES',
  'enumValues': [
    {'value': 'EMPLOYEES', 'label': 'За розстановкою працівників'},
    {'value': 'PREVIOUS', 'label': 'Копія чинного штатного розпису'},
  ],
};

final JsonMap _scheduleMeta = {
  'code': 'hr.staff_schedule',
  'label': 'Штатний розпис',
  'labelPlural': 'Штатні розписи',
  'module': 'payroll',
  'fields': [
    {
      'name': 'effectiveDate',
      'label': 'Вводиться в дію з',
      'kind': 'DATE',
      'required': true,
    },
  ],
  'tables': [
    {
      'name': 'units',
      'label': 'Штатні одиниці',
      'fields': [
        {'name': 'units', 'label': 'Штатних одиниць', 'kind': 'DECIMAL'},
      ],
    },
  ],
  'basedOn': <String>[],
  'postable': true,
  'commands': [
    {
      'method': _scheduleFill,
      'label': 'Заповнити',
      'needs': ['effectiveDate'],
      'params': [_sourceParam],
    },
  ],
};

JsonMap _schedule({String? proposed = 'PREVIOUS'}) => {
  'id': _scheduleId,
  'type': 'hr.staff_schedule',
  'org': orgId,
  'number': 'ШР-000002',
  'date': '2026-11-14',
  'seq': 8,
  'status': 'DRAFT',
  'deletionMark': false,
  'version': 1,
  'basedOn': null,
  'comment': '',
  'header': {'effectiveDate': '2026-12-01'},
  'tables': {'units': <JsonMap>[]},
  'totals': <String, Object?>{},
  'availableActions': [
    {
      'id': _scheduleFill,
      'enabled': true,
      if (proposed != null) 'params': {'source': proposed},
    },
  ],
};

FakeRpc _scheduleRpc({String? proposed = 'PREVIOUS'}) => standardRpc()
  ..onValue('meta.documentTypes', [...documentTypes, _scheduleMeta])
  ..onValue('doc.get', _schedule(proposed: proposed))
  ..on('doc.recalculate', (p) => asJsonMap(p['doc']))
  ..on(_scheduleFill, (p) {
    final doc = asJsonMap(p['doc']);
    return {
      ...doc,
      'tables': {
        'units': [
          {'units': p['source'] == 'PREVIOUS' ? '1.5' : '2'},
        ],
      },
    };
  });

FakeRpc _rpc({bool withWarehouse = true}) => standardRpc()
  ..onValue('meta.documentTypes', [...documentTypes, _countMeta])
  ..onValue('doc.get', _count(withWarehouse: withWarehouse))
  ..on('doc.recalculate', (p) => asJsonMap(p['doc']))
  ..on('inventory.count.fill', (p) => _filled(asJsonMap(p['doc'])));

void main() {
  test('command metadata is parsed from meta.documentTypes', () {
    final meta = DocumentTypeMeta.fromJson(_countMeta);
    expect(meta.commands, hasLength(1));
    final c = meta.commands.single;
    expect(c.method, 'inventory.count.fill');
    expect(c.label, 'Заповнити за обліковими залишками');
    expect(c.hint, 'Додає всі товари з обліковим залишком на складі');
    expect(c.needs, ['warehouse']);
    // Older servers send no commands.
    expect(salesInvoiceType.commands, isEmpty);
  });

  testWidgets('«Заповнити за обліковими залишками» fills the count from the '
      'server and leaves it unsaved', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$_countId');
    final form = app.harness(DocumentFormHarness.kind);
    expect(form.tableTab('goods').text, 'Товари (0)');
    expect(form.command(_fill), isShown);
    expect(app.screen, hidesText('Цукор'));

    await form.command(_fill).tap();

    // the edited document went to the method as {doc}
    final sent = asJsonMap(rpc.lastParams('inventory.count.fill')['doc']);
    expect(sent['id'], _countId);
    expect(asJsonMap(sent['header'])['warehouse'], _warehouseId);
    // The rows from the response replaced the empty grid.
    expect(form.tableTab('goods').text, 'Товари (2)');
    final goods = form.table('goods');
    expect(app.screen, showsText('Сіль'));
    expect(app.screen, showsText('Цукор'));
    expect(goods.columnTexts('Номенклатура'), ['Сіль', 'Цукор']);
    expect(goods, showsText('17,000', times: null));
    // Nothing was saved, and the user is told so.
    expect(rpc.count('doc.save'), 0);
    expect(
      app.screen,
      showsText(
        '«Заповнити за обліковими залишками»: виконано, документ не записано',
      ),
    );
  });

  testWidgets('a command that writes answers the values it gave: they go '
      'into the header as if typed and the form is recalculated', (
    tester,
  ) async {
    const reserve = 'retail.salesReport.reserveCashOrderNumber';
    final rpc = _rpc()
      ..onValue('meta.documentTypes', [
        ...documentTypes,
        {
          ..._countMeta,
          'fields': [
            ...asJsonList(_countMeta['fields']),
            {
              'name': 'cashOrderNumber',
              'label': 'Номер касового ордера',
              'kind': 'STRING',
            },
          ],
          'commands': [
            {'method': reserve, 'label': 'Присвоїти номер касового ордера'},
          ],
        },
      ])
      ..onValue('doc.get', {
        ..._count(),
        'availableActions': [
          {'id': reserve, 'enabled': true},
        ],
      })
      ..onValue(reserve, {'cashOrderNumber': 'ПКО-000007'});
    final app = await pumpApp(tester, rpc, location: '/documents/$_countId');
    final form = app.harness(DocumentFormHarness.kind);

    await form.command(reserve).tap();

    expect(rpc.count(reserve), 1);
    // The number went into the field and the form was recalculated with it.
    final recalculated = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    expect(asJsonMap(recalculated['header'])['cashOrderNumber'], 'ПКО-000007');
    expect(rpc.lastParams('doc.recalculate')['changed'], ['cashOrderNumber']);
    expect(form.field('cashOrderNumber').value, 'ПКО-000007');
    expect(rpc.count('doc.save'), 0);
  });

  // A command marked `onChange` follows the fields it computes from: the form
  // runs it once the typed value is accepted, not on every keystroke.
  testWidgets('a command run on a change of the date runs once the date is '
      'accepted, not per keystroke', (tester) async {
    final rpc = _rpc()
      ..onValue('meta.documentTypes', [
        ...documentTypes,
        {
          ..._countMeta,
          'commands': [
            {
              'method': _fill,
              'label': 'Заповнити за обліковими залишками',
              'onChange': ['date'],
            },
          ],
        },
      ])
      // The server answers the recalculated draft with its commands.
      ..on(
        'doc.recalculate',
        (p) => {
          ...asJsonMap(p['doc']),
          'availableActions': _actions(withWarehouse: true),
        },
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$_countId');
    final form = app.harness(DocumentFormHarness.kind);
    expect(form.tableTab('goods').text, 'Товари (0)');

    for (final typed in ['2', '20', '20.0', '20.03', '20.03.2026']) {
      await form.dateInput.enterText(typed);
    }
    expect(rpc.count(_fill), 0);
    expect(rpc.count('doc.recalculate'), 0);

    await form.dateInput.commit();

    expect(rpc.count('doc.recalculate'), 1);
    expect(rpc.lastParams('doc.recalculate')['changed'], ['date']);
    expect(rpc.count(_fill), 1);
    final sent = asJsonMap(rpc.lastParams(_fill)['doc']);
    expect(sent['date'], '2026-03-20');
    expect(form.tableTab('goods').text, 'Товари (2)');
    expect(rpc.count('doc.save'), 0);
  });

  // Alt+F from a drop-down field of the header.
  // The list field is a button for the browser's semantics; Alt+F must still
  // reach the form, closed or open.
  testWidgets('Alt+F runs the first command from a drop-down field', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('meta.documentTypes', [
        ...documentTypes,
        {
          ..._countMeta,
          'fields': [
            ...asJsonList(_countMeta['fields']),
            {
              'name': 'mode',
              'label': 'Спосіб',
              'kind': 'ENUM',
              'enumValues': [
                {'value': 'FULL', 'label': 'Повна'},
                {'value': 'PART', 'label': 'Вибіркова'},
              ],
            },
          ],
        },
      ]);
    final app = await pumpApp(tester, rpc, location: '/documents/$_countId');
    final form = app.harness(DocumentFormHarness.kind);
    await form.field('mode').focus();
    expect(form.field('mode').hasFocus, isTrue);
    await form.runFirstCommand();
    expect(rpc.count('inventory.count.fill'), 1);
  });

  testWidgets('the command is disabled until the needed header field is '
      'filled', (tester) async {
    final rpc = _rpc(withWarehouse: false);
    final app = await pumpApp(tester, rpc, location: '/documents/$_countId');
    final form = app.harness(DocumentFormHarness.kind);
    expect(form.command(_fill).isEnabled, isFalse);
    expect(app.screen, showsTooltip('Заповніть поля: Склад'));
    await form.command(_fill).tap();
    expect(rpc.count('inventory.count.fill'), 0);
  });

  test('the parameters of a command and the values the server proposes '
      'are parsed', () {
    final meta = DocumentTypeMeta.fromJson(_scheduleMeta);
    expect(meta.commands.single.params.single.name, 'source');
    final doc = Document.fromJson(_schedule());
    expect(doc.availableActions.paramsOf(_scheduleFill), {
      'source': 'PREVIOUS',
    });
    expect(
      Document.fromJson(_schedule(proposed: null)).availableActions
          .paramsOf(_scheduleFill),
      isNull,
    );
  });

  testWidgets('Alt+F asks «Джерело» with the value the server proposes; '
      'Enter, Enter fills with it', (tester) async {
    final rpc = _scheduleRpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$_scheduleId');
    final form = app.harness(DocumentFormHarness.kind);
    await form.runFirstCommand();
    final dialog = app.screen.first(FormDialogHarness.kind);
    expect(dialog.title, 'Заповнити');
    expect(dialog.id, 'command-params');
    expect(dialog.field('source').value, 'PREVIOUS');
    expect(dialog.field('source').text, 'Копія чинного штатного розпису');
    expect(rpc.count(_scheduleFill), 0);
    // The field has the focus. Enter goes to the main button, and Enter there
    // runs the command (Enter on a filled list moves on).
    expect(app.screen.focusedFieldName, 'source');
    await app.screen.keys.enter();
    expect(dialog.saveButton.hasFocus, isTrue);
    expect(dialog.saveButton.label, 'Заповнити (Ctrl+Enter)');
    expect(rpc.count(_scheduleFill), 0);
    await app.screen.keys.enter();
    expect(rpc.count(_scheduleFill), 1);
    expect(rpc.lastParams(_scheduleFill)['source'], 'PREVIOUS');
    expect(asJsonMap(rpc.lastParams(_scheduleFill)['doc'])['id'], _scheduleId);
    expect(app.screen.has(FormDialogHarness.kind), isFalse);
    expect(form.tableTab('units').text, 'Штатні одиниці (1)');
    expect(rpc.count('doc.save'), 0);
  });

  testWidgets('the source can be changed from the keyboard; without a '
      'proposal the default of the field stands', (tester) async {
    final rpc = _scheduleRpc(proposed: null);
    final app = await pumpApp(tester, rpc, location: '/documents/$_scheduleId');
    final form = app.harness(DocumentFormHarness.kind);
    await form.runFirstCommand();
    final dialog = app.screen.first(FormDialogHarness.kind);
    expect(dialog.field('source').value, 'EMPLOYEES');
    await dialog.field('source').choose('Копія чинного штатного розпису');
    await dialog.submit();
    expect(rpc.lastParams(_scheduleFill)['source'], 'PREVIOUS');
  });

  testWidgets('an error of a parameter stands under its field and the '
      'dialog stays; Esc closes it without running', (tester) async {
    final rpc = _scheduleRpc()
      ..onError(
        _scheduleFill,
        const RpcException(
          code: 1001,
          message: 'Помилка перевірки',
          data: {
            'messages': [
              {
                'field': 'source',
                'message': 'На 30.11.2026 немає чинного штатного розпису',
              },
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$_scheduleId');
    final form = app.harness(DocumentFormHarness.kind);
    await form.runFirstCommand();
    final dialog = app.screen.first(FormDialogHarness.kind);
    await dialog.submit();
    expect(app.screen.has(FormDialogHarness.kind), isTrue);
    expect(
      dialog.field('source').errorText,
      'На 30.11.2026 немає чинного штатного розпису',
    );
    await dialog.cancelButton.tap();
    expect(app.screen.has(FormDialogHarness.kind), isFalse);
    expect(form.tableTab('units').text, 'Штатні одиниці (0)');
  });

  testWidgets('a parameter the form hides is not sent', (tester) async {
    final meta = {
      ..._scheduleMeta,
      'commands': [
        {
          'method': _scheduleFill,
          'label': 'Заповнити',
          'params': [
            {
              'name': 'scope',
              'label': 'Охоплення',
              'kind': 'ENUM',
              'required': true,
              'default': 'ALL',
              'enumValues': [
                {'value': 'ALL', 'label': 'Усі працівники'},
                {'value': 'DIVISION', 'label': 'Працівники підрозділу'},
              ],
            },
            {
              'name': 'division',
              'label': 'Підрозділ',
              'kind': 'REF',
              'refType': 'division',
              'visibleWhen': {
                'field': 'scope',
                'in': ['DIVISION'],
              },
              'requiredWhen': {
                'field': 'scope',
                'in': ['DIVISION'],
              },
            },
            {'name': 'value', 'label': 'Значення', 'kind': 'DECIMAL'},
          ],
        },
      ],
    };
    final rpc = _scheduleRpc(proposed: null)
      ..onValue('meta.documentTypes', [...documentTypes, meta]);
    final app = await pumpApp(tester, rpc, location: '/documents/$_scheduleId');
    final form = app.harness(DocumentFormHarness.kind);
    await form.runFirstCommand();
    final dialog = app.screen.first(FormDialogHarness.kind);
    expect(dialog.field('division').exists, isFalse);
    await dialog.field('value').enterText('10');
    await dialog.submit();
    final sent = rpc.lastParams(_scheduleFill);
    expect(sent['scope'], 'ALL');
    expect(sent['value'], isNotNull);
    expect(sent.containsKey('division'), isFalse);
  });

  testWidgets('a server error of the command is shown and the document '
      'stays as it was', (tester) async {
    final rpc = _rpc()
      ..onError(
        'inventory.count.fill',
        const RpcException(
          code: 1001,
          message: 'Оберіть склад, щоб заповнити інвентаризацію',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$_countId');
    final form = app.harness(DocumentFormHarness.kind);
    await form.command(_fill).tap();
    expect(
      app.screen,
      showsTextContaining(
        'Оберіть склад, щоб заповнити інвентаризацію',
        times: null,
      ),
    );
    expect(form.tableTab('goods').text, 'Товари (0)');
  });
}
