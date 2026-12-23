// Tests the standard fields `code` and `name` of a catalog item under the names
// its type gives them (`meta.catalogTypes[].codeLabel`, `nameLabel`): an
// employee keeps the personnel number and the full name there. The card, the
// list and the message of the client check say what the accountant sees; the
// name the server links to the chosen individual (`nameFillFrom`) arrives with
// the links of the choice (`choice.links.calculate`, path `name`), and a
// rejected save puts the focus into the first field with an error.
import 'dart:async';

import 'package:flutter/services.dart';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/catalogs/catalog_item_page/catalog_item_form.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _personA = '0192f000-0000-7000-8000-0000000003a1';
const _personB = '0192f000-0000-7000-8000-0000000003a2';
const _fullName = "Прізвище, ім'я, по батькові";

final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

final _employeeType = <String, Object?>{
  'code': 'employee',
  'label': 'Працівник',
  'labelPlural': 'Працівники',
  'orgScoped': true,
  'codeLabel': 'Табельний номер',
  'nameLabel': _fullName,
  'nameFillFrom': [
    {'field': 'person', 'attr': 'name'},
  ],
  'searchBy': ['code', 'name', 'rnokpp'],
  'fields': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
      'required': true,
    },
    {
      'name': 'person',
      'label': 'Фізична особа',
      'kind': 'REF',
      'refType': 'person',
    },
    {
      'name': 'rnokpp',
      'label': 'РНОКПП',
      'kind': 'STRING',
      'fillFrom': [
        {'field': 'person', 'attr': 'rnokpp'},
      ],
    },
    {'name': 'position', 'label': 'Посада', 'kind': 'STRING', 'summary': true},
  ],
};

final _personType = <String, Object?>{
  'code': 'person',
  'label': 'Фізична особа',
  'labelPlural': 'Фізичні особи',
  'nameComputed': true,
  'nameLabel': _fullName,
  'fields': [
    {'name': 'rnokpp', 'label': 'РНОКПП', 'kind': 'STRING', 'summary': true},
  ],
};

JsonMap _person(String id, String code, String name, String rnokpp) => {
  'id': id,
  'type': 'person',
  'code': code,
  'name': name,
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'version': 1,
  'data': {'rnokpp': rnokpp},
};

final _persons = [
  _person(_personA, '00001', 'Гончаренко Віталій Петрович', '3000000381'),
  _person(_personB, '00002', 'Литвин Оксана Миколаївна', '3000000382'),
];

FakeRpc _rpc() {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [
      ...catalogTypes,
      _employeeType,
      _personType,
    ])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on(
      'catalog.new',
      (_) => {
        'item': {
          'name': '',
          'parent': null,
          'isGroup': false,
          'data': {'org': orgId},
        },
      },
    )
    ..on('catalog.get', (p) => _persons.firstWhere((i) => i['id'] == p['id']))
    // The server's links give the name and the РНОКПП of the chosen individual
    // when these fields are blank or still hold those of the individual chosen
    // before.
    ..on('choice.links.calculate', (p) {
      final values = asJsonMap(p['values']);
      final previous = asJsonMap(p['previous'] ?? const <String, Object?>{});
      JsonMap? of(Object? id) =>
          _persons.where((i) => i['id'] == id).firstOrNull;
      final now = of(values['person']);
      final before = of(previous['person']);
      if (now == null) return {'changes': <Object?>[], 'notices': <Object?>[]};
      final name = (values['name'] ?? '').toString();
      return {
        'changes': [
          if (name.isEmpty || name == before?['name'])
            {'path': 'name', 'value': now['name']},
          {'path': 'rnokpp', 'value': asJsonMap(now['data'])['rnokpp']},
        ],
        'notices': <Object?>[],
      };
    });
  final base = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    if (p['type'] == 'person') return page(_persons);
    if (p['type'] == 'employee') {
      return page([
        {
          'id': '0192f000-0000-7000-8000-0000000003e1',
          'type': 'employee',
          'code': '0001',
          'name': 'Гончаренко Віталій Петрович',
          'isGroup': false,
          'parent': null,
          'deletionMark': false,
          'data': {'org': orgId, 'position': 'Менеджер'},
        },
      ]);
    }
    return base(p);
  });
  return rpc;
}

Future<TestApp> _openNew(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('employee'),
  );
  unawaited(app.router.push(AppRoutes.newCatalogItem('employee')));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app;
}

/// Chooses the individual at [position] (0-based) in the «Фізична особа»
/// picker.
Future<void> _choosePerson(TestApp app, int position) async {
  await app.catalogItem.field('person').openPicker();
  await app.screen.picker.chooseRow(position);
}

void main() {
  testWidgets('the card and the list name the standard fields as the type '
      'says: «Табельний номер», «Прізвище, ім\'я, по батькові»', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.catalog('employee'),
    );
    expect(app.screen, showsText('Табельний номер'));
    expect(app.screen, showsText(_fullName));
    expect(app.screen, hidesText('Назва'));

    unawaited(app.router.push(AppRoutes.newCatalogItem('employee')));
    await tester.pumpAndSettle();
    final card = app.catalogItem;
    expect(card.code.meta.label, 'Табельний номер');
    expect(card.name.meta.label, _fullName);
  }, variant: _desktop);

  testWidgets('a card whose code is a word of the program has no «Код»', (
    tester,
  ) async {
    final person = {..._persons.first, 'code': 'pfu', 'internalCode': true};
    final rpc = _rpc()..on('catalog.get', (_) => person);
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.catalogItem('person', _personA),
    );
    expect(app.catalogItem.field('rnokpp'), isShown);
    expect(app.screen, hidesText('Код'));
    expect(app.screen, hidesText('pfu'));
  }, variant: _desktop);

  testWidgets(
    'the empty code of a new item says the program gives it on save',
    (tester) async {
      final app = await _openNew(tester, _rpc());
      final card = app.catalogItem;
      expect(card.code.meta.hint, codeOnSaveHint);
      expect(card.code.hintText, codeOnSaveHint);
    },
    variant: _desktop,
  );

  testWidgets('the person fills the full name and the РНОКПП at once; a '
      'name still of the person before follows the new one', (tester) async {
    final rpc = _rpc();
    final app = await _openNew(tester, rpc);
    final card = app.catalogItem;
    expect(card.name.text, isEmpty);

    await _choosePerson(app, 0);
    final sent = rpc.lastParams('choice.links.calculate');
    expect(sent['changed'], ['person']);
    expect(asJsonMap(sent['values'])['name'], '');
    expect(card.name.text, 'Гончаренко Віталій Петрович');
    expect(card.field('rnokpp').text, '3000000381');

    await _choosePerson(app, 1);
    final again = rpc.lastParams('choice.links.calculate');
    expect(asJsonMap(again['previous']), {'person': _personA});
    expect(asJsonMap(again['values'])['name'], 'Гончаренко Віталій Петрович');
    expect(card.name.text, 'Литвин Оксана Миколаївна');
    expect(card.field('rnokpp').text, '3000000382');
  }, variant: _desktop);

  testWidgets('a name typed by hand stays when the person changes', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _openNew(tester, rpc);
    final card = app.catalogItem;
    await _choosePerson(app, 0);
    await card.name.commitText('Гончаренко В. П.');
    await _choosePerson(app, 1);
    expect(card.name.text, 'Гончаренко В. П.');
  }, variant: _desktop);

  testWidgets('a refused save: the message names the field as the card '
      'does, the focus goes into it — not into «Табельний номер»', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _openNew(tester, rpc);
    final card = app.catalogItem;
    await card.field('position').commitText('Менеджер');
    await card.saveAndClose();
    expect(rpc.count('catalog.save'), 0);
    expect(app.screen, showsText('Не заповнено поле «$_fullName»'));
    expect(app.screen.focusedFieldName, 'name');

    // Ctrl+S does the same.
    await card.field('position').focus();
    await card.save();
    expect(app.screen.focusedFieldName, 'name');
  }, variant: _desktop);
}
