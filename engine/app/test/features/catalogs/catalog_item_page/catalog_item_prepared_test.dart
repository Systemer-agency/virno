// Tests the card of a new catalog item with an initial body: the body is kept
// in the client's memory under a one-time key
// (`/catalogs/<type>/new?draft=<key>`) and is laid over the new item that
// `catalog.new` returns; nothing is saved by itself; after a reload (the key is
// gone) an ordinary empty card opens; a field the type does not have is
// reported above the card, not lost. Whoever put the body is told what became
// of the card; an addition to the `catalogCard` slot sees that the card was
// opened with an initial body.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/catalogs/catalog_extensions.dart';
import 'package:oblik/features/catalogs/catalog_slots.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/target_opener.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_composite.dart';
import '../../../support/test_app.dart';
import '../../../support/unknown_fields.dart';

const _savedId = '0192f000-0000-7000-8000-0000000000b7';

/// A module made up for the test: a line over the fields of a card opened
/// with an initial body.
final _markModule = ClientModule(
  'test_mark',
  label: 'Позначка',
  contributes: [
    catalogCard.add(
      CatalogExtension(
        wrap: (ctx, fields) => ctx.prepared
            ? Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const Text(
                    'Вміст підготовлено — перевірте',
                    key: Key('test-prepared-mark'),
                  ),
                  Expanded(child: fields),
                ],
              )
            : fields,
      ),
    ),
  ],
);

/// What `catalog.save` answered last: `catalog.get` of the saved item.
JsonMap? _lastSaved;

/// A catalog made up for the test: a reference in the card and one in the
/// rows of its table part.
const _contractType = {
  'code': 'contract',
  'label': 'Договір',
  'labelPlural': 'Договори',
  'hierarchical': false,
  'orgScoped': false,
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
    },
    {'name': 'paymentDays', 'label': 'Днів на оплату', 'kind': 'STRING'},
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
        },
        {'name': 'qty', 'label': 'Кількість', 'kind': 'STRING'},
      ],
    },
  ],
};

/// The names of the items as the server shows them (`catalog.get`).
const _names = {
  alphaId: 'ТОВ «Альфа»',
  betaId: 'ТОВ «Бета»',
  itemChairId: 'Стілець офісний',
};

/// The catalogs of the server: the fixtures with «Адреса» of the
/// counterparty a composite value, and [_contractType].
List<JsonMap> _types() => [...catalogTypesWithAddress(), _contractType];

/// With [newGate] or [getGate], the server answers `catalog.new` or
/// `catalog.get` only once they complete (the frames before the answer are
/// checked).
FakeRpc _rpc({Future<void>? newGate, Future<void>? getGate}) => standardRpc()
  ..onValue('meta.catalogTypes', _types())
  ..on('catalog.get', (p) async {
    await getGate;
    if (p['id'] == _savedId) return _lastSaved;
    final name = _names[p['id']];
    if (name == null) {
      throw const RpcException(
        code: RpcErrorCode.notFound,
        message: 'Елемент не знайдено',
      );
    }
    return {'id': p['id'], 'type': p['type'], 'code': '', 'name': name};
  })
  ..on('catalog.new', (p) async {
    await newGate;
    return {
      'item': {
        'name': '',
        'parent': null,
        'isGroup': false,
        'data': {'kind': 'LEGAL', 'vatPayer': false},
      },
    };
  })
  ..on('catalog.save', (p) {
    final item = asJsonMap(p['item']);
    // The fake server rejects what the live one rejects, at every level.
    final meta = CatalogTypeMeta.fromJson(
      asJsonMap(_types().firstWhere((t) => t['code'] == p['type'])),
    );
    final unknown = unknownCatalogFields(meta, item);
    if (unknown.isNotEmpty) throw unknownFieldsError(unknown);
    return _lastSaved = {
      ...item,
      'id': item['id'] ?? _savedId,
      'code': '000000042',
      'version': 1,
      'deletionMark': false,
    };
  });

JsonMap _body() => {
  'name': 'ТОВ «Бета-Опт»',
  'parent': null,
  'isGroup': false,
  'data': {'edrpou': '12345678', 'kind': 'LEGAL', 'vatPayer': true},
};

Future<(TestApp, List<PreparedFormOutcome>, String)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  JsonMap? body,
}) async {
  final app = await pumpApp(
    tester,
    rpc,
    modules: [...clientModules, _markModule],
  );
  final heard = <PreparedFormOutcome>[];
  final key = app.container
      .read(targetOpenerProvider)
      .openCatalogItem(
        type: 'counterparty',
        body: body ?? _body(),
        onOutcome: heard.add,
      );
  await tester.pumpAndSettle();
  return (app, heard, key);
}

WidgetHarness _mark(TestApp app) =>
    app.screen.byKey(WidgetHarness.kind, const Key('test-prepared-mark'));

void main() {
  testWidgets('the card starts from the body over the blank of catalog.new, '
      'unsaved', (tester) async {
    final rpc = _rpc();
    final (app, heard, key) = await _open(tester, rpc);
    expect(app.location, '/catalogs/counterparty/new?draft=$key');
    expect(rpc.count('catalog.new'), 1);
    expect(rpc.count('catalog.save'), 0);
    final card = app.catalogItem;
    expect(card.name.text, 'ТОВ «Бета-Опт»');
    expect(card.field('edrpou').text, '12345678');
    expect(card.field('vatPayer').value, isTrue);
    expect(card.isDirty, isTrue);
    expect(_mark(app), isShown);
    final opened = heard.single as PreparedFormOpened;
    expect(opened.notAccepted, isEmpty);
    expect(asJsonMap(opened.body['data'])['edrpou'], '12345678');
  });

  testWidgets('Ctrl+S saves it as usual; the caller hears the save and, after '
      'Ctrl+Enter, the close', (tester) async {
    final rpc = _rpc();
    final (app, heard, _) = await _open(tester, rpc);
    await app.catalogItem.save();
    final sent = asJsonMap(rpc.lastParams('catalog.save')['item']);
    expect(sent['name'], 'ТОВ «Бета-Опт»');
    expect(asJsonMap(sent['data'])['edrpou'], '12345678');
    expect(app.location, '/catalogs/counterparty/$_savedId');
    expect(_mark(app), isShown);
    expect((heard[1] as PreparedFormSaved).id, _savedId);
    await app.catalogItem.saveAndClose();
    expect(heard.last, isA<PreparedFormClosed>());
    expect((heard.last as PreparedFormClosed).saved, isTrue);
  });

  testWidgets('a field the type has not is said over the card and to the '
      'caller', (tester) async {
    final body = _body();
    asJsonMap(body['data'])['discountCard'] = 'X-1';
    body['bogusTop'] = 1;
    final (app, heard, _) = await _open(tester, _rpc(), body: body);
    const lines = [
      'Поле «bogusTop» не прийнято: у довідника «Контрагент» такого '
          'реквізиту немає',
      'Поле «discountCard» не прийнято: у довідника «Контрагент» такого поля '
          'немає',
    ];
    // This is the same strip as over the form of a document, not an error.
    final strip = app.catalogItem.byKey(
      NoticeBannerHarness.kind,
      const Key('prepared-not-accepted'),
    );
    expect(strip.message, 'Не все з підготовленого вмісту прийнято');
    expect(strip.details, lines);
    expect(app.catalogItem.name.text, 'ТОВ «Бета-Опт»');
    expect((heard.single as PreparedFormOpened).notAccepted, lines);
    // The card can be saved: nothing the type does not have goes to the server.
    await app.catalogItem.save();
    expect(app.location, '/catalogs/counterparty/$_savedId');
  });

  // The card must not show «ТОВ «Альфа-Маркет»» from the body while
  // Ctrl+S saves the contract with Бета-Опт.
  testWidgets('the names beside the references are the server\'s only — in '
      'every frame, in the card and in the rows of a table part', (
    tester,
  ) async {
    // The new item comes immediately, the names only after the frames below.
    final gate = Completer<void>();
    final rpc = _rpc(getGate: gate.future);
    final app = await pumpApp(
      tester,
      rpc,
      modules: [...clientModules, _markModule],
    );
    app.container
        .read(targetOpenerProvider)
        .openCatalogItem(
          type: 'contract',
          body: {
            'name': 'Договір перевірки',
            'data': {
              'counterparty': betaId,
              r'counterparty$': 'ТОВ «Альфа»',
              'paymentDays': '30',
              'goods': [
                {'item': itemChairId, r'item$': 'Товар підмінений', 'qty': '1'},
              ],
            },
          },
        );
    // The frames while the server has not answered: never a name of the body.
    for (var i = 0; i < 60; i++) {
      await tester.pump(const Duration(milliseconds: 5));
      expect(app.screen, hidesTextContaining('ТОВ «Альфа»'), reason: '$i');
      expect(app.screen, hidesTextContaining('Товар підмінений'));
    }
    // Those frames were the ones of the wait for the names: the new item is
    // there and the names have been requested.
    expect(rpc.count('catalog.new'), 1);
    expect(rpc.count('catalog.get'), greaterThan(0));
    expect(app.location, startsWith('/catalogs/contract/new'));
    gate.complete();
    await tester.pumpAndSettle();
    final card = app.catalogItem;
    expect(card.field('counterparty').text, 'ТОВ «Бета»');
    expect(card.tables, showsTextContaining('Стілець офісний'));
    expect(app.screen, hidesTextContaining('ТОВ «Альфа»'));
    await card.save();
    final sent = asJsonMap(
      asJsonMap(rpc.lastParams('catalog.save')['item'])['data'],
    );
    expect(sent['counterparty'], betaId);
    expect(sent[r'counterparty$'], 'ТОВ «Бета»');
  });

  // The address must not show the `presentation` of the body («м. Львів,
  // вул. Фальшива, 99») while the server writes the one made of the parts
  // (Київ); an unknown part must not make the card unsavable.
  testWidgets('a composite value: only its described parts are taken — never '
      'the presentation of the body, in no frame; an unknown part is named, '
      'and the card saves', (tester) async {
    final gate = Completer<void>();
    final rpc = _rpc(newGate: gate.future);
    final app = await pumpApp(
      tester,
      rpc,
      modules: [...clientModules, _markModule],
    );
    final heard = <PreparedFormOutcome>[];
    app.container
        .read(targetOpenerProvider)
        .openCatalogItem(
          type: 'counterparty',
          body: {
            'name': 'ТОВ «Адреса-Перевірка»',
            'data': {
              'kind': 'LEGAL',
              'edrpou': '12345678',
              'address': {
                'locality': 'Київ',
                'street': 'Хрещатик',
                'building': '1',
                'presentation': 'м. Львів, вул. Фальшива, 99',
                r'street$': 'вул. Фальшива',
                'zz': 'прихована частина',
              },
            },
          },
          onOutcome: heard.add,
        );
    for (var i = 0; i < 60; i++) {
      await tester.pump(const Duration(milliseconds: 5));
      expect(app.screen, hidesTextContaining('Львів'), reason: '$i');
      expect(app.screen, hidesTextContaining('Фальшива'), reason: '$i');
    }
    expect(rpc.count('catalog.new'), 1);
    gate.complete();
    await tester.pumpAndSettle();
    final card = app.catalogItem;
    expect(app.screen, hidesTextContaining('Львів'));
    expect(app.screen, hidesTextContaining('Фальшива'));
    expect(card.field('address').text, contains('Хрещатик'));
    const line =
        'Частину «zz» поля «Адреса» не прийнято: у цього поля такої частини '
        'немає';
    expect(
      card
          .byKey(NoticeBannerHarness.kind, const Key('prepared-not-accepted'))
          .details,
      [line],
    );
    expect((heard.single as PreparedFormOpened).notAccepted, [line]);
    // The card saves: the fake server refuses an unknown part, as the live.
    await card.save();
    expect(app.location, '/catalogs/counterparty/$_savedId');
    final address = asJsonMap(
      asJsonMap(
        asJsonMap(rpc.lastParams('catalog.save')['item'])['data'],
      )['address'],
    );
    expect(address, {
      'locality': 'Київ',
      'street': 'Хрещатик',
      'building': '1',
    });
  });

  // The card keeps the body on a failure of the network.
  testWidgets('the names could not be asked (the network): the error with '
      '«Повторити», which opens the card with the body', (tester) async {
    final rpc = _rpc()
      ..onError(
        'catalog.get',
        const RpcException(
          code: RpcErrorCode.network,
          message: 'Сервер недоступний',
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      modules: [...clientModules, _markModule],
    );
    final heard = <PreparedFormOutcome>[];
    app.container
        .read(targetOpenerProvider)
        .openCatalogItem(
          type: 'contract',
          body: {
            'name': 'Договір перевірки',
            'data': {'counterparty': betaId},
          },
          onOutcome: heard.add,
        );
    await tester.pumpAndSettle();
    final error = app.catalogItem.first(ErrorPanelHarness.kind);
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
    expect(app.catalogItem.name.text, 'Договір перевірки');
    expect(app.catalogItem.field('counterparty').text, 'ТОВ «Бета»');
    expect(_mark(app), isShown);
    expect(heard.single, isA<PreparedFormOpened>());
  });

  testWidgets('a reference the server does not know or does not show is empty '
      'and named over the card', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      modules: [...clientModules, _markModule],
    );
    final heard = <PreparedFormOutcome>[];
    app.container
        .read(targetOpenerProvider)
        .openCatalogItem(
          type: 'contract',
          body: {
            'name': 'Договір перевірки',
            'data': {
              'counterparty': '0192f000-0000-7000-8000-00000000ffff',
              r'counterparty$': 'ТОВ «Альфа»',
            },
          },
          onOutcome: heard.add,
        );
    await tester.pumpAndSettle();
    final card = app.catalogItem;
    expect(card.field('counterparty').value, isNull);
    expect(app.screen, hidesTextContaining('ТОВ «Альфа»'));
    const line =
        'Значення поля «Контрагент» не прийнято: такого елемента немає або '
        'він вам недоступний';
    expect(
      card
          .byKey(NoticeBannerHarness.kind, const Key('prepared-not-accepted'))
          .details,
      [line],
    );
    expect((heard.single as PreparedFormOpened).notAccepted, [line]);
  });

  testWidgets('after a reload the key is gone: an ordinary empty card', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/catalogs/counterparty/new?draft=abcdefghijkm',
      modules: [...clientModules, _markModule],
    );
    expect(app.catalogItem.name.text, isEmpty);
    expect(app.catalogItem.isDirty, isFalse);
    expect(_mark(app).exists, isFalse);
  });

  testWidgets(
    'closed without saving: the usual question, then the caller hears '
    'it',
    (tester) async {
      final (app, heard, _) = await _open(tester, _rpc());
      await app.catalogItem.close();
      await app.harness(UnsavedChangesDialogHarness.kind).discardButton.tap();
      expect((heard.last as PreparedFormClosed).saved, isFalse);
    },
  );
}
