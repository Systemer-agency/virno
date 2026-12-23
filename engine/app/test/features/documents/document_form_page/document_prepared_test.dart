// Tests the form of a new document with an initial body. The body is held in
// the client's memory under a one-time key
// (`/documents/new/<type>?draft=<key>`); the form starts from it and calls
// `doc.recalculate` immediately, so the fields, sums and warnings come from the
// server. Nothing is saved or posted by itself; a reload (the key is gone)
// opens an ordinary empty form; what the server does not accept is shown, not
// lost. Whoever put the body there is told what became of the form, and an
// addition to the slot `documentForm` sees that the form was opened with an
// initial body (the seam for a «check it» mark).
import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/documents/document_extensions.dart';
import 'package:oblik/features/documents/document_slots.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/target_opener.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/unknown_fields.dart';

const _savedId = '0192f000-0000-7000-8000-0000000000f7';

/// A module made up for the test: a strip on a form opened with an initial
/// body, as the module of a build may add one.
final _markModule = ClientModule(
  'test_mark',
  label: 'Позначка',
  contributes: [
    documentForm.add(
      DocumentExtension(
        banner: (ctx) => ctx.prepared
            ? const NoticeBanner(
                tone: StatusTone.info,
                strip: true,
                text: 'Вміст підготовлено — перевірте перед записом',
              )
            : null,
      ),
    ),
  ],
);

final _modules = [...clientModules, _markModule];

/// The names of the items as the server shows them (`catalog.get`); an id it
/// does not know returns 1004.
const _names = {
  alphaId: 'ТОВ «Альфа»',
  betaId: 'ТОВ «Бета»',
  warehouseId: 'Основний склад',
  itemChairId: 'Стілець офісний',
  itemTableId: 'Стіл письмовий',
};

/// When [gate] is given, the server answers `catalog.get` only once it
/// completes, so the frames before the response can be checked.
FakeRpc _rpc({Future<void>? gate}) => standardRpc()
  ..onValue('doc.new', invoiceJson(id: null))
  ..on('catalog.get', (p) async {
    await gate;
    final name = _names[p['id']];
    if (name == null) {
      throw const RpcException(
        code: RpcErrorCode.notFound,
        message: 'Елемент не знайдено',
      );
    }
    return {'id': p['id'], 'type': p['type'], 'code': '', 'name': name};
  })
  ..on('doc.save', (p) {
    // The server refuses a key the type has not, as the real one does.
    final unknown = unknownDocumentFields(
      salesInvoiceType,
      asJsonMap(p['doc']),
    );
    if (unknown.isNotEmpty) throw unknownFieldsError(unknown);
    final doc = recalcInvoice(asJsonMap(p['doc']));
    return {
      ...doc,
      'id': doc['id'] ?? _savedId,
      'number': 'РН-000013',
      'version': ((doc['version'] as int?) ?? 0) + 1,
      'status': p['post'] == true ? 'POSTED' : 'DRAFT',
    };
  });

/// A body prepared by a module: the counterparty, the warehouse, five chairs at
/// 100, without sums (the server computes them). It carries an id and a version
/// of a draft that must not reach the saved document, and names beside the
/// references that are not the names of those items: a form must never show
/// them, or the user would check one item and save another.
JsonMap _body() => asJsonMap(jsonDecode(jsonEncode(_bodyLiteral)));

const _spoofed = ['ТОВ «Підмінений»', 'Склад «Підмінений»', 'Товар підмінений'];

const _bodyLiteral = {
  'id': draftId,
  'version': 0,
  'type': 'trade.sales_invoice',
  'org': orgId,
  'date': '2026-03-18',
  'header': {
    'counterparty': alphaId,
    r'counterparty$': 'ТОВ «Підмінений»',
    r'counterparty$role$': 'Підмінена роль',
    'warehouse': warehouseId,
    r'warehouse$': 'Склад «Підмінений»',
    'vatMode': 'ON_TOP',
  },
  'tables': {
    'goods': [
      {
        'item': itemChairId,
        r'item$': 'Товар підмінений',
        'qty': '5',
        'price': '100',
      },
    ],
  },
};

/// Checks that no text of the body beside a reference is on the screen.
void _noSpoofedText(TestApp app) {
  for (final s in _spoofed) {
    expect(app.screen, hidesTextContaining(s), reason: s);
  }
}

const _mark = 'Вміст підготовлено — перевірте перед записом';

Future<(TestApp, List<PreparedFormOutcome>, String)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  JsonMap? body,
  String type = 'trade.sales_invoice',
}) async {
  final app = await pumpApp(tester, rpc, modules: _modules);
  final heard = <PreparedFormOutcome>[];
  final key = app.container
      .read(targetOpenerProvider)
      .openDocument(type: type, body: body ?? _body(), onOutcome: heard.add);
  await tester.pumpAndSettle();
  return (app, heard, key);
}

void main() {
  testWidgets('the form starts from the body and asks doc.recalculate at once: '
      'the sums are the server\'s, nothing is saved', (tester) async {
    final rpc = _rpc();
    final (app, heard, key) = await _open(tester, rpc);
    expect(app.location, '/documents/new/trade.sales_invoice?draft=$key');
    // The body is laid over the server's new document, on the date of the body.
    expect(rpc.lastParams('doc.new'), {
      'type': 'trade.sales_invoice',
      'org': orgId,
      'date': '2026-03-18',
    });
    expect(rpc.count('doc.save'), 0);
    final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    // A new draft: the id and the version of the body are not taken.
    expect(sent['id'], isNull);
    expect(sent['version'], 0);
    expect(sent['status'], 'DRAFT');
    expect(sent['date'], '2026-03-18');
    expect(asJsonMap(sent['header'])['counterparty'], alphaId);
    // No text of the body beside a value is sent anywhere.
    expect(
      [
        ...asJsonMap(sent['header']).keys,
        for (final r in asJsonList(asJsonMap(sent['tables'])['goods']))
          ...asJsonMap(r).keys,
      ].where((k) => k.contains(r'$')),
      isEmpty,
    );
    // The values of the body go as typed: the server fills and clears what
    // depends on them (the only contract of the counterparty).
    expect(rpc.lastParams('doc.recalculate')['changed'], [
      'counterparty',
      'warehouse',
      'vatMode',
      'goods[0].item',
      'goods[0].qty',
      'goods[0].price',
    ]);
    final form = app.documentForm;
    expect(form.field('counterparty').text, 'ТОВ «Альфа»');
    expect(form.field('warehouse').text, 'Основний склад');
    expect(form.table('goods'), showsTextContaining('Стілець офісний'));
    _noSpoofedText(app);
    expect(form.totalFigure('total'), contains('600,00'));
    expect(form.isDirty, isTrue);
    expect(form.subtitle, contains('(новий)'));
    expect(form.bannerTexts, contains(_mark));
    // The keyboard is where it is in an ordinary new form.
    expect(form.field('date').hasFocus, isTrue);
    final opened = heard.single as PreparedFormOpened;
    expect(asJsonMap(opened.body['totals'])['total'], '600.00');
    expect(opened.notAccepted, isEmpty);
  });

  // What the user types while the prepared form opens replaces the prepared
  // date as the user's own change: the field counts as changed, and the module
  // learns of it with the save. No single field is marked; the mark of the form
  // stays, because the form came from the module.
  testWidgets('typed while the prepared form opens: a change of the person, '
      'saved and heard as such', (tester) async {
    final gate = Completer<void>();
    final rpc = _rpc(gate: gate.future);
    final app = await pumpApp(tester, rpc, modules: _modules);
    final heard = <PreparedFormOutcome>[];
    HarnessSettle.framesOnly();
    app.container
        .read(targetOpenerProvider)
        .openDocument(
          type: 'trade.sales_invoice',
          body: _body(),
          onOutcome: heard.add,
        );
    await app.screen.settle();
    expect(app.screen, showsTextContaining('Відкриття документа'));
    await app.screen.keys.typeKeys('15112026');
    gate.complete();
    HarnessSettle.reset();
    await app.screen.settle();
    final form = app.documentForm;
    expect(form.field('date').hasFocus, isTrue);
    await form.field('date').commit();
    expect(form.isDirty, isTrue);
    await form.save();
    expect(asJsonMap(rpc.lastParams('doc.save')['doc'])['date'], '2026-11-15');
    final saved = heard.whereType<PreparedFormSaved>().single;
    expect(saved.body['date'], '2026-11-15');
    expect(app.documentForm.bannerTexts, contains(_mark));
  });

  testWidgets(
    'Ctrl+S saves it as usual: the address of the saved document, the '
    'mark stays, the caller hears the save and the close',
    (tester) async {
      final rpc = _rpc();
      final (app, heard, _) = await _open(tester, rpc);
      await app.documentForm.save();
      expect(rpc.lastParams('doc.save')['post'], isFalse);
      expect(asJsonMap(rpc.lastParams('doc.save')['doc'])['id'], isNull);
      expect(app.location, '/documents/$_savedId');
      expect(app.documentForm.bannerTexts, contains(_mark));
      final saved = heard[1] as PreparedFormSaved;
      expect(saved.id, _savedId);
      expect(saved.posted, isFalse);
      // Ctrl+Enter posts and closes the form, as always
      await app.documentForm.post();
      expect(rpc.lastParams('doc.save')['post'], isTrue);
      expect((heard[2] as PreparedFormSaved).posted, isTrue);
      expect((heard.last as PreparedFormClosed).saved, isTrue);
      expect(heard, hasLength(4));
    },
  );

  testWidgets(
    'closed without saving: the usual question, then the caller hears '
    'it',
    (tester) async {
      final (app, heard, _) = await _open(tester, _rpc());
      await app.documentForm.close();
      await app.documentForm.leaveDialog.discardButton.tap();
      expect(app.location, '/');
      expect((heard.last as PreparedFormClosed).saved, isFalse);
    },
  );

  testWidgets('after a reload the key is gone: an ordinary empty form, no '
      'mark', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/new/trade.sales_invoice?draft=abcdefghijkm',
      modules: _modules,
    );
    expect(rpc.count('doc.new'), 1);
    final form = app.documentForm;
    expect(form.isDirty, isFalse);
    expect(form.bannerTexts, isNot(contains(_mark)));
  });

  testWidgets('what the type has not is said over the form, not sent to the '
      'server, and the caller hears it', (tester) async {
    final rpc = _rpc();
    final body = _body();
    asJsonMap(body['header'])['discountCard'] = 'X-1';
    asJsonMap(asJsonList(asJsonMap(body['tables'])['goods']).first)['bogus'] =
        '1';
    asJsonMap(body['tables'])['hologram'] = [
      {'a': 1},
    ];
    final (app, heard, _) = await _open(tester, rpc, body: body);
    const lines = [
      'Поле «discountCard» не прийнято: у шапці документа виду «Реалізація '
          'товарів і послуг» такого поля немає',
      'Поле «bogus» у рядку 1 табличної частини «Товари» не прийнято: такого '
          'поля немає',
      'Табличну частину «hologram» не прийнято: у документа виду «Реалізація '
          'товарів і послуг» такої немає',
    ];
    final strip = app.documentForm.byKey(
      NoticeBannerHarness.kind,
      const Key('prepared-not-accepted'),
    );
    expect(strip.message, 'Не все з підготовленого вмісту прийнято');
    expect(strip.details, lines);
    final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    expect(asJsonMap(sent['header']).containsKey('discountCard'), isFalse);
    expect(asJsonMap(sent['tables']).containsKey('hologram'), isFalse);
    expect(
      asJsonMap(asJsonList(asJsonMap(sent['tables'])['goods']).first)
          .containsKey('bogus'),
      isFalse,
    );
    // The rest of the body is in the form.
    expect(app.documentForm.field('counterparty').text, 'ТОВ «Альфа»');
    expect((heard.single as PreparedFormOpened).notAccepted, lines);
    // the strip closes
    await strip.close();
    expect(
      app.documentForm
          .byKey(NoticeBannerHarness.kind, const Key('prepared-not-accepted'))
          .exists,
      isFalse,
    );
  });

  testWidgets('what the server does not take (1001) stays in the form with its '
      'words, at the field, and the caller hears it', (tester) async {
    final rpc = _rpc()
      ..onError(
        'doc.recalculate',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Документ містить помилки',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'header.counterparty',
                'message': 'Контрагента не знайдено',
              },
            ],
          },
        ),
      );
    final (app, heard, _) = await _open(tester, rpc);
    final form = app.documentForm;
    expect(form.field('counterparty').errorText, 'Контрагента не знайдено');
    expect(form.field('counterparty').text, 'ТОВ «Альфа»');
    final opened = heard.single as PreparedFormOpened;
    expect(opened.notAccepted, ['Контрагента не знайдено']);
  });

  // A rejected first recalculation must not leave the body on the screen with
  // its own names, or «ТОВ «Альфа-Маркет»» would be shown while Бета-Опт is
  // saved.
  testWidgets('the names beside the references are the server\'s only — in '
      'every frame, also when the first doc.recalculate refuses, in the '
      'header and in the rows', (tester) async {
    for (final refuses in [false, true]) {
      // The names come only after N frames: the frames between are checked.
      final gate = Completer<void>();
      final rpc = _rpc(gate: gate.future);
      if (refuses) {
        rpc.onError(
          'doc.recalculate',
          const RpcException(
            code: RpcErrorCode.validation,
            message: 'Документ містить помилки',
            data: {
              'kind': 'VALIDATION',
              'messages': [
                {'field': 'goods[0].vatRate', 'message': 'Невідома ставка ПДВ'},
              ],
            },
          ),
        );
      }
      final app = await pumpApp(tester, rpc, modules: _modules);
      final body = _body();
      // The id is that of Бета, but the name beside it says Альфа.
      asJsonMap(body['header'])
        ..['counterparty'] = betaId
        ..[r'counterparty$'] = 'ТОВ «Альфа»';
      app.container
          .read(targetOpenerProvider)
          .openDocument(type: 'trade.sales_invoice', body: body);
      // Every frame from the call until the server names the references: the
      // body is there, but its names never are.
      for (var i = 0; i < 60; i++) {
        await tester.pump(const Duration(milliseconds: 5));
        _noSpoofedText(app);
        expect(
          app.screen,
          hidesTextContaining('ТОВ «Альфа»'),
          reason: 'frame $i, refuses: $refuses',
        );
      }
      // Those were the frames spent waiting for the names.
      expect(rpc.count('catalog.get'), greaterThan(0));
      expect(app.screen, showsTextContaining('Відкриття документа'));
      gate.complete();
      await tester.pumpAndSettle();
      final form = app.documentForm;
      expect(form.field('counterparty').text, 'ТОВ «Бета»');
      expect(form.field('warehouse').text, 'Основний склад');
      expect(form.table('goods'), showsTextContaining('Стілець офісний'));
      expect(app.screen, hidesTextContaining('ТОВ «Альфа»'));
      _noSpoofedText(app);
    }
  });

  // A server that fails to respond does not mean «no such item».
  testWidgets('the names could not be asked (the network): the error of the '
      'page with «Повторити», which opens the form with the body', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onError(
        'catalog.get',
        const RpcException(
          code: RpcErrorCode.network,
          message: 'Сервер недоступний',
        ),
      );
    final (app, heard, _) = await _open(tester, rpc);
    final error = app.documentForm.loadError;
    expect(error.canRetry, isTrue);
    expect(heard, isEmpty);
    rpc.on(
      'catalog.get',
      (p) => {
        'id': p['id'],
        'type': p['type'],
        'code': '',
        'name': _names[p['id']],
      },
    );
    await error.retry();
    expect(app.documentForm.field('counterparty').text, 'ТОВ «Альфа»');
    expect(app.documentForm.bannerTexts, contains(_mark));
    expect(heard.single, isA<PreparedFormOpened>());
  });

  // A reference in the body to a document that the user may not see must not
  // make the server reject the first recalculation, which would fail the whole
  // form, lose the body and name the kind of the document in the error.
  testWidgets('a reference to a document the person may not see: the field is '
      'empty, the line names neither its kind nor its number, the rest of the '
      'body is in place — in the header and in a row', (tester) async {
    const hidden = '0192f000-0000-7000-8000-00000000d0c5';
    const refusal = RpcException(
      code: RpcErrorCode.auth,
      message:
          'Немає права «Перегляд» для документів «Нарахування зарплати». '
          'Ваші ролі: Бухгалтер з ПДВ',
      data: {'kind': 'FORBIDDEN'},
    );
    // The invoice with a reference to any document in the header and in a row
    // (as `vat.tax_invoice.sourceDocument`).
    final meta = {
      ...salesInvoiceMeta,
      'fields': [
        ...asJsonList(salesInvoiceMeta['fields']),
        {
          'name': 'sourceDocument',
          'label': 'Документ-підстава',
          'kind': 'REF',
          'refType': 'document',
        },
      ],
      'tables': [
        for (final t in asJsonList(salesInvoiceMeta['tables']))
          if (asJsonMap(t)['name'] == 'goods')
            {
              ...asJsonMap(t),
              'fields': [
                ...asJsonList(asJsonMap(t)['fields']),
                {
                  'name': 'basis',
                  'label': 'Підстава',
                  'kind': 'REF',
                  'refType': 'document',
                },
              ],
            }
          else
            t,
      ],
    };
    bool mentionsHidden(JsonMap doc) =>
        asJsonMap(doc['header'])['sourceDocument'] == hidden ||
        asJsonList(asJsonMap(doc['tables'])['goods'])
            .any((r) => asJsonMap(r)['basis'] == hidden);
    final rpc = _rpc()
      ..onValue('meta.documentTypes', [
        for (final t in documentTypes)
          if (t['code'] == 'trade.sales_invoice') meta else t,
      ])
      ..on('doc.get', (p) {
        if (p['id'] == hidden) throw refusal;
        return invoiceJson();
      })
      // The server rejects a recalculation with the reference, as the live
      // server does for this user.
      ..on('doc.recalculate', (p) {
        final doc = asJsonMap(p['doc']);
        if (mentionsHidden(doc)) throw refusal;
        return recalcInvoice(doc);
      });
    final body = _body();
    asJsonMap(body['header'])
      ..['sourceDocument'] = hidden
      ..[r'sourceDocument$'] = 'ФАЛЬШ документ';
    asJsonMap(asJsonList(asJsonMap(body['tables'])['goods']).first)['basis'] =
        hidden;
    final (app, heard, _) = await _open(tester, rpc, body: body);
    final form = app.documentForm;
    expect(form.field('sourceDocument').value, isNull);
    expect(form.field('counterparty').text, 'ТОВ «Альфа»');
    expect(form.table('goods'), showsTextContaining('Стілець офісний'));
    expect(app.screen, hidesTextContaining('Нарахування'));
    expect(app.screen, hidesTextContaining('ФАЛЬШ'));
    const lines = [
      'Значення поля «Документ-підстава» не прийнято: такого елемента немає '
          'або він вам недоступний',
      'Значення поля «Підстава» у рядку 1 табличної частини «Товари» не '
          'прийнято: такого елемента немає або він вам недоступний',
    ];
    expect(
      form
          .byKey(NoticeBannerHarness.kind, const Key('prepared-not-accepted'))
          .details,
      lines,
    );
    final opened = heard.single as PreparedFormOpened;
    expect(opened.notAccepted, lines);
    // The recalculation went without the reference.
    expect(
      mentionsHidden(asJsonMap(rpc.lastParams('doc.recalculate')['doc'])),
      isFalse,
    );
  });

  testWidgets('a reference the server does not know or does not show is empty '
      'and named over the form, never shown by the name of the body', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onError(
        'doc.recalculate',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Документ містить помилки',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'header.counterparty', 'message': 'Немає такого'},
            ],
          },
        ),
      );
    final body = _body();
    asJsonMap(body['header'])['counterparty'] =
        '0192f000-0000-7000-8000-00000000ffff';
    final (app, heard, _) = await _open(tester, rpc, body: body);
    final form = app.documentForm;
    expect(form.field('counterparty').value, isNull);
    _noSpoofedText(app);
    const line =
        'Значення поля «Контрагент» не прийнято: такого елемента немає або '
        'він вам недоступний';
    expect(
      form
          .byKey(NoticeBannerHarness.kind, const Key('prepared-not-accepted'))
          .details,
      [line],
    );
    expect((heard.single as PreparedFormOpened).notAccepted, contains(line));
  });

  // `number`, `comment`, `org` and `date` in the header are not header fields,
  // so doc.save must not reject the whole document over them («Невідоме поле
  // «number»…»), which the user could not fix.
  testWidgets('the requisites of a document inside the header are not taken '
      'and are said over the form; the form stays savable', (tester) async {
    final rpc = _rpc();
    final body = _body();
    asJsonMap(body['header']).addAll({
      'number': 'HDR-1',
      'comment': 'у шапці',
      'org': org2Id,
      'date': '2020-01-01',
    });
    final (app, heard, _) = await _open(tester, rpc, body: body);
    final header = asJsonMap(
      asJsonMap(rpc.lastParams('doc.recalculate')['doc'])['header'],
    );
    for (final k in ['number', 'comment', 'org', 'date']) {
      expect(header.containsKey(k), isFalse, reason: k);
    }
    final lines = [
      for (final k in ['number', 'comment', 'org', 'date'])
        'Поле «$k» не прийнято: у шапці документа виду «Реалізація товарів і '
            'послуг» такого поля немає',
    ];
    expect(
      app.documentForm
          .byKey(NoticeBannerHarness.kind, const Key('prepared-not-accepted'))
          .details,
      lines,
    );
    expect((heard.single as PreparedFormOpened).notAccepted, lines);
    await app.documentForm.save();
    expect(app.location, '/documents/$_savedId');
  });

  // Found live: a body without a date in a working period locked to its
  // end got no date, and doc.recalculate refused it («Не заповнено поле
  // «Дата»»).
  testWidgets('a body without a date takes the date of a new draft; the '
      'working period locked to its end — the date of the server\'s blank', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('period.lock.get', {'org': orgId, 'lockDate': '2026-03-31'});
    final body = _body()..remove('date');
    final (_, heard, _) = await _open(tester, rpc, body: body);
    expect(rpc.lastParams('doc.new'), {
      'type': 'trade.sales_invoice',
      'org': orgId,
    });
    final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    expect(sent['date'], '2026-03-15');
    expect((heard.single as PreparedFormOpened).notAccepted, isEmpty);
  });

  testWidgets('a body of another type is refused, said on the page and to the '
      'caller', (tester) async {
    final body = _body()..['type'] = 'cash.bank_receipt';
    final (app, heard, _) = await _open(tester, _rpc(), body: body);
    expect(
      app.documentForm.loadError.message,
      contains('документ іншого виду («Надходження на банківський рахунок»)'),
    );
    expect(
      (heard.first as PreparedFormRefused).reason,
      contains('Надходження на банківський рахунок'),
    );
    expect(heard.last, isA<PreparedFormClosed>());
  });

  testWidgets('a refusal of the type by the server (no right to create) is the '
      'error of the page', (tester) async {
    final rpc = _rpc()
      ..onError(
        'doc.recalculate',
        const RpcException(
          code: RpcErrorCode.auth,
          message: 'Немає права «Створення» для документа «Реалізація»',
          data: {'kind': 'FORBIDDEN'},
        ),
      );
    final (app, heard, _) = await _open(tester, rpc);
    expect(app.documentForm.loadError.message, contains('Немає права'));
    expect(
      (heard.first as PreparedFormRefused).reason,
      contains('Немає права'),
    );
  });
}
