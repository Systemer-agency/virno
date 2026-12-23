import 'dart:async';

// Tests «Ввести на підставі» driven by `doc.basedOnOption.list`: an unavailable
// entry explains why and offers the right document instead; `doc.new` runs
// before the source is left, and its rejection appears as a dialog over the
// source, not as an error page.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Key, Size;
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'based_on_harness.dart';

const _reasonA1 =
    'Податкову накладну на це надходження складає постачальник «ТОВ «Альфа»» '
    'і реєструє її в ЄРПН (п. 201.1, 201.10 ПКУ). Ваш податковий кредит — за '
    'його ПН: створіть «Вхідну податкову накладну» на підставі '
    'цього документа.';

JsonMap _type(String code, String label) => {
  'code': code,
  'label': label,
  'labelPlural': label,
  'module': 'vat',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
    },
  ],
  'tables': <JsonMap>[],
  'basedOn': ['trade.sales_invoice'],
  'postable': true,
};

JsonMap _draft(String type) => {
  'id': draftId,
  'type': type,
  'org': orgId,
  'number': '',
  'date': '2026-03-20',
  'status': 'DRAFT',
  'version': 0,
  'basedOn': invoiceId,
  'header': {'counterparty': alphaId, r'counterparty$': 'ТОВ «Альфа»'},
  'tables': <String, Object?>{},
  'totals': <String, Object?>{},
};

final _options = [
  {
    'type': 'vat.incoming_tax_invoice',
    'label': 'Вхідна податкова накладна',
    'available': true,
    'needsPost': false,
  },
  {
    'type': 'vat.tax_invoice',
    'label': 'Податкова накладна',
    'available': false,
    'reason': _reasonA1,
    'needsPost': false,
    'alternative': 'vat.incoming_tax_invoice',
    'alternativeLabel': 'Вхідна податкова накладна',
  },
];

/// One document per source, as the server declares it for tax invoices
/// (`DocumentTypeMeta::one_per_base` of `mod-vat`): `doc.basedOnOption.list`
/// marks such an entry `unique` with the question's `hint`, and marks an entry
/// whose alternative is one of them `alternativeUnique`.
const _onePerBase = {
  'vat.tax_invoice':
      'Друга податкова накладна на ту саму подію подвоїть податкові '
      "зобов'язання (п. 201.1 ПКУ). Щоб змінити суми, складіть "
      'розрахунок коригування до наявної.',
  'vat.incoming_tax_invoice':
      'Повторна реєстрація тієї самої податкової накладної постачальника '
      'подвоїть податковий кредит (п. 198.6 ПКУ).',
};

/// [options] of `doc.basedOnOption.list` as the server sends them.
Object? _asServer(Object? options) => options is! List
    ? options
    : [
        for (final o in options)
          {
            ...asJsonMap(o),
            if (_onePerBase[asJsonMap(o)['type']] case final hint?) ...{
              'unique': true,
              'hint': hint,
            },
            if (_onePerBase.containsKey(asJsonMap(o)['alternative']))
              'alternativeUnique': true,
          },
      ];

FakeRpc _rpc({String status = 'POSTED', Object? options}) => standardRpc()
  ..onValue('meta.documentTypes', [
    ...documentTypes,
    _type('vat.tax_invoice', 'Податкова накладна'),
    _type('vat.incoming_tax_invoice', 'Вхідна податкова накладна'),
  ])
  ..onValue('doc.get', invoiceJson(status: status))
  ..onValue('doc.movements.get', movementsJson)
  ..onValue('doc.basedOnOption.list', _asServer(options ?? _options));

void main() {
  testWidgets('a click on the submenu opened by hovering keeps it open', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
    );
    await app.documentForm.openMore();
    final menu = BasedOnMenuHarness(tester);
    await menu.submenu.hover();
    expect(menu.option('vat.tax_invoice'), isShown);

    // The accountant clicks the entry the pointer has just opened.
    await menu.submenu.click();
    expect(menu.option('vat.tax_invoice'), isShown);
  });

  testWidgets(
    'an unavailable tax invoice explains why and creates the incoming one',
    (tester) async {
      final rpc = _rpc()
        ..onValue('doc.new', _draft('vat.incoming_tax_invoice'));
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final menu = await app.documentForm.openBasedOn();
      expect(rpc.lastParams('doc.basedOnOption.list'), {'id': invoiceId});

      final item = menu.option('vat.tax_invoice');
      expect(item, isShown);
      expect(menu.isMarkedUnavailable('vat.tax_invoice'), isTrue);
      // Available entries come first, as the server ordered them.
      expect(
        menu.option('vat.incoming_tax_invoice').rect.top,
        lessThan(item.rect.top),
      );

      await item.tap();
      final dialog = app.screen.basedOnUnavailable;
      expect(dialog, isShown);
      expect(app.screen, showsText(_reasonA1));
      expect(app.location, '/documents/$invoiceId');
      expect(rpc.count('doc.new'), 0);

      expect(
        dialog.alternativeButton.label,
        'Створити «Вхідна податкова накладна»',
      );
      await dialog.alternativeButton.tap();
      expect(rpc.lastParams('doc.new'), {
        'type': 'vat.incoming_tax_invoice',
        'org': orgId,
        'basedOn': invoiceId,
        'date': '2026-03-20',
      });
      expect(
        app.location,
        '/documents/new/vat.incoming_tax_invoice?basedOn=$invoiceId',
      );
      // The new form uses the received draft: no second doc.new.
      expect(rpc.count('doc.new'), 1);
      expect(app.screen, showsText('Вхідна податкова накладна *'));
      expect(app.screen, showsText('(новий) від 20.03.2026'));
    },
  );

  group('the incoming ПН of this receipt is already registered', () {
    const vpnId = '0192f000-0000-7000-8000-0000000000f5';
    const deletedId = '0192f000-0000-7000-8000-0000000000f6';
    JsonMap node(
      String id,
      String type,
      String number, {
      bool deleted = false,
    }) => {
      'id': id,
      'type': type,
      'number': number,
      'date': '2026-03-15',
      'status': 'POSTED',
      'deletionMark': deleted,
      'link': {'kind': 'BASED_ON', 'also': <String>[]},
      'children': <JsonMap>[],
    };
    FakeRpc rpcWithRelated(List<JsonMap> children) => _rpc()
      ..onValue('doc.new', _draft('vat.incoming_tax_invoice'))
      ..onValue('links.get', {
        'roots': [
          {
            ...node(invoiceId, 'trade.sales_invoice', 'РН-000012'),
            'link': null,
            'children': children,
          },
        ],
      });

    // On НТ-000024 the reason says ВПН-000025 already exists, and the main
    // button must not create a second, pre-filled incoming ПН (п. 198.6 ПКУ:
    // one tax credit per supplier's tax invoice). The server rejects a second
    // ВПН for the same receipt, so the dialog only opens the registered one.
    testWidgets('the main button opens it; no «Створити ще одну»', (
      tester,
    ) async {
      final rpc = rpcWithRelated([
        node(vpnId, 'vat.incoming_tax_invoice', 'ВПН-000025'),
        node(
          deletedId,
          'vat.incoming_tax_invoice',
          'ВПН-000020',
          deleted: true,
        ),
        node(paymentId, 'cash.bank_receipt', 'НБ-000004'),
      ]);
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final menu = await app.documentForm.openBasedOn();
      await menu.chooseOption('vat.tax_invoice');
      expect(rpc.lastParams('links.get'), {'id': invoiceId});

      final dialog = app.screen.basedOnUnavailable;
      final open = dialog.openButton(vpnId);
      expect(open, showsText('Відкрити ВПН-000025'));
      expect(open.look, ButtonLook.filled);
      // Marked for deletion and other kinds are not offered.
      expect(dialog.openButton(deletedId), isNotShown);
      expect(dialog.openButton(paymentId), isNotShown);
      expect(dialog.alternativeButton, isNotShown);
      expect(app.screen, hidesText('Створити ще одну'));
      expect(app.screen, hidesText('Створити «Вхідна податкова накладна»'));

      // Enter presses the main button.
      await app.screen.keys.enter();
      expect(app.location, '/documents/$vpnId');
      expect(rpc.count('doc.new'), 0);
    });

    // The server's refusal of the second ВПН itself (mod-vat
    // `based_on_check`): the entry is unavailable, its reason names the
    // registered one, and the dialog opens it.
    testWidgets('the refused second registration opens the existing one', (
      tester,
    ) async {
      const reason =
          'За надходженням «Надходження товарів і послуг НТ-000024 від '
          '15.03.2026» уже зареєстровано вхідну податкову накладну '
          '«Вхідна податкова накладна ВПН-000025 від '
          '15.03.2026»: відкрийте її.';
      final rpc =
          rpcWithRelated([
            node(vpnId, 'vat.incoming_tax_invoice', 'ВПН-000025'),
          ])..onValue(
            'doc.basedOnOption.list',
            _asServer([
              {
                'type': 'vat.incoming_tax_invoice',
                'label': 'Вхідна податкова накладна',
                'available': false,
                'reason': reason,
                'needsPost': false,
              },
            ]),
          );
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final menu = await app.documentForm.openBasedOn();
      await menu.chooseOption('vat.incoming_tax_invoice');
      final dialog = app.screen.basedOnUnavailable;
      expect(dialog, isShown);
      expect(app.screen, showsText(reason));
      expect(app.screen, hidesText('Створити ще одну'));
      expect(dialog.openButton(vpnId).look, ButtonLook.filled);
      await app.screen.keys.enter();
      expect(app.location, '/documents/$vpnId');
      expect(rpc.count('doc.new'), 0);
    });

    testWidgets('only a deleted one: «Створити …» is the main button again', (
      tester,
    ) async {
      final rpc = rpcWithRelated([
        node(
          deletedId,
          'vat.incoming_tax_invoice',
          'ВПН-000020',
          deleted: true,
        ),
      ]);
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final menu = await app.documentForm.openBasedOn();
      await menu.chooseOption('vat.tax_invoice');
      final create = app.screen.basedOnUnavailable.alternativeButton;
      expect(create.look, ButtonLook.filled);
      expect(app.screen, showsText('Створити «Вхідна податкова накладна»'));
    });
  });

  // The available entry «Вхідна податкова накладна» right above must not open a
  // second ВПН for the same receipt with no notice; for a partly paid contract
  // the duplicate even passes posting.
  group('an available tax invoice entry on a source that already has one', () {
    const vpnId = '0192f000-0000-7000-8000-0000000000f5';
    const pnId = '0192f000-0000-7000-8000-0000000000f7';
    const deletedId = '0192f000-0000-7000-8000-0000000000f6';
    JsonMap node(
      String id,
      String type,
      String number, {
      bool deleted = false,
    }) => {
      'id': id,
      'type': type,
      'number': number,
      'date': '2026-03-15',
      'status': 'POSTED',
      'deletionMark': deleted,
      'link': {'kind': 'BASED_ON', 'also': <String>[]},
      'children': <JsonMap>[],
    };
    final options = [
      ..._options,
      {
        'type': 'cash.bank_receipt',
        'label': 'Надходження на банківський рахунок',
        'available': true,
        'needsPost': false,
      },
    ];
    FakeRpc rpcWithRelated(List<JsonMap> children, {String? draftType}) =>
        _rpc(options: options)
          ..onValue('doc.new', _draft(draftType ?? 'vat.incoming_tax_invoice'))
          ..onValue('links.get', {
            'roots': [
              {
                ...node(invoiceId, 'trade.sales_invoice', 'РН-000012'),
                'link': null,
                'children': children,
              },
            ],
          });

    testWidgets('asks first: «Відкрити ВПН-…» is the main button (Enter)', (
      tester,
    ) async {
      final rpc = rpcWithRelated([
        node(vpnId, 'vat.incoming_tax_invoice', 'ВПН-000025'),
        node(
          deletedId,
          'vat.incoming_tax_invoice',
          'ВПН-000020',
          deleted: true,
        ),
        node(paymentId, 'cash.bank_receipt', 'НБ-000004'),
      ]);
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final menu = await app.documentForm.openBasedOn();
      await menu.chooseOption('vat.incoming_tax_invoice');
      expect(rpc.lastParams('links.get'), {'id': invoiceId});
      final dialog = app.screen.basedOnDuplicate;
      expect(dialog, isShown);
      expect(
        app.screen,
        showsTextContaining('вже введено: ВПН-000025 від 15.03.2026.'),
      );
      expect(app.screen, showsTextContaining('п. 198.6 ПКУ'));
      final open = dialog.openButton(vpnId);
      expect(open.look, ButtonLook.filled);
      expect(open, showsText('Відкрити ВПН-000025'));
      expect(dialog.openButton(deletedId), isNotShown);
      expect(dialog.openButton(paymentId), isNotShown);
      final again = dialog.createAnotherButton;
      expect(again.look, ButtonLook.text);
      expect(again, showsText('Створити ще одну'));
      expect(app.location, '/documents/$invoiceId');
      expect(rpc.count('doc.new'), 0);

      await app.screen.keys.enter();
      expect(app.location, '/documents/$vpnId');
      expect(rpc.count('doc.new'), 0);
    });

    testWidgets('«Створити ще одну» creates; «Закрити» does nothing', (
      tester,
    ) async {
      final rpc = rpcWithRelated([
        node(vpnId, 'vat.incoming_tax_invoice', 'ВПН-000025'),
      ]);
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      var menu = await form.openBasedOn();
      await menu.chooseOption('vat.incoming_tax_invoice');
      await app.screen.basedOnDuplicate.closeDismissButton.tap();
      expect(app.screen.basedOnDuplicate, isNotShown);
      expect(app.location, '/documents/$invoiceId');
      expect(rpc.count('doc.new'), 0);

      menu = await form.openBasedOn();
      await menu.chooseOption('vat.incoming_tax_invoice');
      await app.screen.basedOnDuplicate.createAnotherButton.tap();
      expect(rpc.count('doc.new'), 1);
      expect(
        app.location,
        '/documents/new/vat.incoming_tax_invoice?basedOn=$invoiceId',
      );
    });

    testWidgets('an outgoing ПН on the same event asks the same way', (
      tester,
    ) async {
      final rpc =
          rpcWithRelated([
            node(pnId, 'vat.tax_invoice', 'ПН-000007'),
          ], draftType: 'vat.tax_invoice')..onValue(
            'doc.basedOnOption.list',
            _asServer([
              {
                'type': 'vat.tax_invoice',
                'label': 'Податкова накладна',
                'available': true,
                'needsPost': false,
              },
            ]),
          );
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final menu = await app.documentForm.openBasedOn();
      await menu.chooseOption('vat.tax_invoice');
      final dialog = app.screen.basedOnDuplicate;
      expect(dialog, isShown);
      expect(app.screen, showsTextContaining('розрахунок коригування'));
      final open = dialog.openButton(pnId);
      expect(open.label, 'Відкрити ПН-000007');
      await open.tap();
      expect(app.location, '/documents/$pnId');
      expect(rpc.count('doc.new'), 0);
    });

    testWidgets('only a deleted one: created at once, no question', (
      tester,
    ) async {
      final rpc = rpcWithRelated([
        node(
          deletedId,
          'vat.incoming_tax_invoice',
          'ВПН-000020',
          deleted: true,
        ),
      ]);
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final menu = await app.documentForm.openBasedOn();
      await menu.chooseOption('vat.incoming_tax_invoice');
      expect(app.screen.basedOnDuplicate, isNotShown);
      expect(rpc.count('doc.new'), 1);
      expect(
        app.location,
        '/documents/new/vat.incoming_tax_invoice?basedOn=$invoiceId',
      );
    });

    testWidgets('a second payment on the source is not asked about', (
      tester,
    ) async {
      final rpc = rpcWithRelated([
        node(paymentId, 'cash.bank_receipt', 'НБ-000004'),
      ], draftType: 'cash.bank_receipt');
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final menu = await app.documentForm.openBasedOn();
      await menu.chooseOption('cash.bank_receipt');
      expect(app.screen.basedOnDuplicate, isNotShown);
      expect(rpc.count('links.get'), 0);
      expect(rpc.count('doc.new'), 1);
      expect(
        app.location,
        '/documents/new/cash.bank_receipt?basedOn=$invoiceId',
      );
    });

    testWidgets('the unavailable ПН → «Створити «…»» does not ask twice', (
      tester,
    ) async {
      final rpc = rpcWithRelated([]);
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final menu = await app.documentForm.openBasedOn();
      await menu.chooseOption('vat.tax_invoice');
      final create = app.screen.basedOnUnavailable.alternativeButton;
      expect(create.label, 'Створити «Вхідна податкова накладна»');
      await create.tap();
      expect(app.screen.basedOnDuplicate, isNotShown);
      // The dialog read «Структура підпорядкованості» once; no second ask.
      expect(rpc.count('links.get'), 1);
      expect(rpc.count('doc.new'), 1);
      expect(
        app.location,
        '/documents/new/vat.incoming_tax_invoice?basedOn=$invoiceId',
      );
    });
  });

  testWidgets('«Закрити» leaves the source as it is', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final menu = await app.documentForm.openBasedOn();
    await menu.chooseOption('vat.tax_invoice');
    await app.screen.basedOnUnavailable.closeDismissButton.tap();
    expect(app.screen.basedOnUnavailable, isNotShown);
    expect(app.location, '/documents/$invoiceId');
    expect(rpc.count('doc.new'), 0);
  });

  testWidgets('a refusal of doc.new is a dialog over the source document', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onError(
        'doc.new',
        const RpcException(
          code: RpcErrorCode.businessRule,
          message: 'У документі немає ПДВ',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final menu = await app.documentForm.openBasedOn();
    await menu.chooseOption('vat.incoming_tax_invoice');
    final dialog = app.screen.basedOnError;
    expect(dialog, isShown);
    expect(app.screen, showsText('У документі немає ПДВ'));
    expect(app.location, '/documents/$invoiceId');
    expect(app.screen, hidesText('Повторити'));
    expect(dialog.dismissButton.label, 'Закрити');
    await dialog.dismiss();
    expect(app.screen, showsText('РН-000012 від 15.03.2026'));
  });

  testWidgets('needsPost offers to post the source and then creates', (
    tester,
  ) async {
    final rpc =
        _rpc(
            status: 'DRAFT',
            options: [
              {
                'type': 'vat.tax_invoice',
                'label': 'Податкова накладна',
                'available': true,
                'needsPost': true,
                'reason':
                    'Документ «Реалізація товарів і послуг РН-000012» ще не '
                    'проведено: ПН складається за першою подією.',
              },
            ],
          )
          ..on(
            'doc.save',
            (p) => {
              ...asJsonMap(p['doc']),
              'version': 4,
              'status': p['post'] == true ? 'POSTED' : 'DRAFT',
            },
          )
          ..onValue('doc.new', _draft('vat.tax_invoice'));
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final menu = await app.documentForm.openBasedOn();
    await menu.chooseOption('vat.tax_invoice');
    final ask = app.screen.basedOnNeedsPost;
    expect(ask, isShown);
    expect(rpc.count('doc.save'), 0);
    await app.screen.basedOnPostAndCreateButton.tap();
    expect(rpc.lastParams('doc.save')['post'], isTrue);
    expect(rpc.lastParams('doc.new')['type'], 'vat.tax_invoice');
    expect(app.location, '/documents/new/vat.tax_invoice?basedOn=$invoiceId');
  });

  testWidgets(
    'a new document refused by the server offers the way back to the source',
    (tester) async {
      final rpc = _rpc()
        ..onError(
          'doc.new',
          const RpcException(
            code: RpcErrorCode.businessRule,
            message: _reasonA1,
          ),
        );
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents/new/vat.tax_invoice?basedOn=$invoiceId',
      );
      expect(app.screen, showsText(_reasonA1));
      expect(app.screen, hidesText('Повторити'));
      expect(app.screen.backToSourceButton, isShown);
    },
  );

  testWidgets('the error page of a new document has the focus: Esc closes '
      'it (w3-verify: a service type opened from its journal)', (tester) async {
    final rpc = _rpc()
      ..onError(
        'doc.new',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Документ «Закриття місяця» створюється автоматично',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/documents');
    unawaited(app.router.push('/documents/new/vat.tax_invoice'));
    await tester.pumpAndSettle();
    expect(
      app.screen,
      showsText('Документ «Закриття місяця» створюється автоматично'),
    );
    await app.screen.keys.escape();
    expect(app.location, '/documents');
  });

  testWidgets('an older server without doc.basedOnOption.list: static list', (
    tester,
  ) async {
    final rpc = _rpc();
    rpc.on(
      'doc.basedOnOption.list',
      (_) => throw const RpcException(
        code: RpcErrorCode.methodNotFound,
        message: 'Метод не підтримується',
      ),
    );
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final menu = await app.documentForm.openBasedOn();
    expect(menu.option('cash.bank_receipt'), isShown);
    expect(menu.option('vat.tax_invoice'), isShown);
    expect(menu.unavailableMarks, 0);
  });

  // The source reads its state again when a document created from it closes.
  // Otherwise, after «Провести і закрити» of a customs declaration created from
  // a receipt, the receipt keeps warning «ПДВ і мито при ввезенні ще не
  // відображено» until F5.
  testWidgets('the source reads its state again when the document entered '
      'on it closes', (tester) async {
    final rpc = _rpc()..onValue('doc.new', _draft('vat.incoming_tax_invoice'));
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final menu = await app.documentForm.openBasedOn();
    await menu.chooseOption('vat.incoming_tax_invoice');
    expect(
      app.location,
      '/documents/new/vat.incoming_tax_invoice?basedOn=$invoiceId',
    );
    final reads = rpc.count('doc.get');

    final form = app.documentForm;
    await form.close();
    await form.leaveDialog.discard();
    expect(app.location, '/documents/$invoiceId');
    expect(rpc.count('doc.get'), greaterThan(reads));
  });

  group('the date of the new document', () {
    // The working period of the fixtures is March 2026 (server date
    // 20.03.2026); the source is dated 15.03.2026.
    Future<FakeRpc> enter(WidgetTester tester, {required bool byBase}) async {
      final rpc =
          _rpc(
              options: [
                {
                  'type': 'vat.incoming_tax_invoice',
                  'label': 'Вхідна податкова накладна',
                  'available': true,
                  'needsPost': false,
                },
              ],
            )
            ..onValue('meta.documentTypes', [
              ...documentTypes,
              {
                ..._type(
                  'vat.incoming_tax_invoice',
                  'Вхідна податкова накладна',
                ),
                if (byBase) 'datedByBase': true,
              },
            ])
            ..onValue('doc.new', _draft('vat.incoming_tax_invoice'));
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents/$invoiceId',
        store: {'session.period': '2026-03'},
      );
      final menu = await app.documentForm.openBasedOn();
      await menu.chooseOption('vat.incoming_tax_invoice');
      return rpc;
    }

    testWidgets('a type dated by its base takes the date of the base', (
      tester,
    ) async {
      final rpc = await enter(tester, byBase: true);
      expect(rpc.lastParams('doc.new')['date'], '2026-03-15');
    });

    testWidgets('another type — the working date, not before the base', (
      tester,
    ) async {
      final rpc = await enter(tester, byBase: false);
      expect(rpc.lastParams('doc.new')['date'], '2026-03-20');
    });
  });

  // «Ввести на підставі» must not be only in «⋮», which an accountant coming
  // from BAS does not open: in BAS it is a button on the form's toolbar.
  group('«На підставі ▾» of the title bar and Alt+B', () {
    testWidgets('the button stands after «Провести ▾», before «⋮», and '
        'opens the same kinds as «⋮»', (tester) async {
      final rpc = _rpc()
        ..onValue('doc.new', _draft('vat.incoming_tax_invoice'));
      // Wide enough for one line of the buttons with the test font.
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents/$invoiceId',
        window: const Size(2560, 1000),
      );
      final form = app.documentForm;
      final button = form.basedOnButton;
      expect(button, isShown);
      expect(button.isEnabled, isTrue);
      expect(button.tooltip, 'Ввести на підставі (Alt+B)');
      expect(button.rect.left, greaterThan(form.mainButton.rect.right));
      expect(button.rect.right, lessThan(form.moreButton.rect.left));

      final menu = await form.openBasedOnButton();
      expect(menu.option('vat.incoming_tax_invoice'), isShown);
      expect(menu.isMarkedUnavailable('vat.tax_invoice'), isTrue);
      await menu.chooseOption('vat.incoming_tax_invoice');
      expect(
        app.location,
        '/documents/new/vat.incoming_tax_invoice?basedOn=$invoiceId',
      );
      expect(rpc.count('doc.new'), 1);
    });

    testWidgets('without the mouse: Alt+B from a field opens the kinds, ↓ '
        'and Enter enter the first one', (tester) async {
      final rpc = _rpc()
        ..onValue('doc.new', _draft('vat.incoming_tax_invoice'));
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      await form.comment.focus();
      final menu = await form.openBasedOnByKey();
      expect(menu.option('vat.incoming_tax_invoice'), isShown);
      await menu.keys.arrowDown();
      await menu.keys.enter();
      expect(
        app.location,
        '/documents/new/vat.incoming_tax_invoice?basedOn=$invoiceId',
      );
    });

    testWidgets('«⋮» names the key beside its entry', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
      );
      final menu = await app.documentForm.openMore();
      expect(
        menu.item(const Key('doc-based-on')).label,
        'Ввести на підставі (Alt+B)',
      );
    });

    testWidgets('a new document: the button waits for the first save and '
        'says why; Alt+B says the same', (tester) async {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents/new/trade.sales_invoice',
      );
      final form = app.documentForm;
      final button = form.basedOnButton;
      expect(button.isEnabled, isFalse);
      expect(
        button.tooltip,
        'Спершу запишіть документ: на підставі вводять записаний',
      );
      await form.keys.basedOn();
      expect(
        app.screen.snack.message,
        'Спершу запишіть документ: на підставі вводять записаний',
      );
      expect(rpc.count('doc.new'), 1); // the draft of the form itself
    });

    testWidgets('a kind with nothing to enter on it has no button', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        _rpc(options: const <Object?>[]),
        location: '/documents/$invoiceId',
      );
      expect(app.documentForm.hasBasedOnButton, isFalse);
    });

    testWidgets('a phone has no button: the entry of «⋮», and Alt+B of an '
        'attached keyboard opens the kinds there', (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
        window: WindowSize.phone,
      );
      final form = app.documentForm;
      expect(form.hasBasedOnButton, isFalse);
      final menu = await form.openBasedOnByKey();
      expect(menu.option('vat.incoming_tax_invoice'), isShown);
    });
  });
}
