// Tests «Назва» that the server composes on save
// (`meta.catalogTypes[].nameComputed`, «Фізична особа»: «Прізвище Ім'я По
// батькові»): the quick card of a new item does not ask for it, the full card
// shows it read-only with where it comes from, and the text typed in the field
// goes to the fields the name is made of (`catalog.new {name}`), not into it.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _hint = 'Складається з прізвища, імені й по батькові';
const _personId = '0192f000-0000-7000-8000-0000000000c1';
const _newCpId = '0192f000-0000-7000-8000-0000000000f2';

final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

final _personType = <String, Object?>{
  'code': 'person',
  'label': 'Фізична особа',
  'labelPlural': 'Фізичні особи',
  'quick': ['code', 'lastName', 'firstName', 'middleName'],
  'nameComputed': true,
  'nameHint': _hint,
  'searchBy': ['code', 'name', 'rnokpp'],
  'fields': [
    {
      'name': 'lastName',
      'label': 'Прізвище',
      'kind': 'STRING',
      'required': true,
    },
    {
      'name': 'firstName',
      'label': "Власне ім'я",
      'kind': 'STRING',
      'required': true,
    },
    {'name': 'middleName', 'label': 'По батькові', 'kind': 'STRING'},
    {'name': 'address', 'label': 'Адреса', 'kind': 'TEXT'},
  ],
};

final _person = <String, Object?>{
  'id': _personId,
  'type': 'person',
  'code': '00001',
  'name': 'Шевчук Олена Петрівна',
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'version': 1,
  'data': {
    'lastName': 'Шевчук',
    'firstName': 'Олена',
    'middleName': 'Петрівна',
  },
};

/// The invoice's counterparty as a catalog whose name the server composes of
/// the last and the first name: the quick card from the document field.
List<JsonMap> _typesWithComputedCounterparty() => [
  for (final t in catalogTypes)
    if (t['code'] == 'counterparty')
      {
        ...t,
        'nameComputed': true,
        'nameHint': _hint,
        'fields': _personType['fields'],
        'quick': _personType['quick'],
      }
    else
      t,
];

/// The server's `catalog.new` for such a type: the typed words go to the last,
/// the first and the middle name, and the name stays empty.
JsonMap _newFromTyped(Map<String, Object?> p) {
  final words = (p['name'] as String? ?? '').split(' ')
    ..removeWhere((w) => w.isEmpty);
  const keys = ['lastName', 'firstName', 'middleName'];
  return {
    'item': {
      'name': '',
      'parent': null,
      'isGroup': false,
      'data': {
        for (var i = 0; i < words.length && i < keys.length; i++)
          keys[i]: words[i],
      },
    },
  };
}

Future<TestApp> _openQuick(
  WidgetTester tester,
  FakeRpc rpc,
  String typed,
) async {
  final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
  final screen = app.screen;
  await app.documentForm.field('counterparty').clear();
  await screen.keys.typeText(typed);
  await screen.awaitRefSuggest();
  await screen.keys.enter();
  return app;
}

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('choice.links.calculate', {
    'changes': <Object?>[],
    'notices': <Object?>[],
  });

void main() {
  testWidgets('the full card shows the composed name read-only with its '
      'hint, not as a Tab stop; the focus starts in the first field', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('meta.catalogTypes', [...catalogTypes, _personType])
      ..on('catalog.get', (_) => _person);
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.catalogItem('person', _personId),
    );
    final card = app.catalogItem;
    expect(card, isShown);
    final name = card.name;
    expect(name.text, 'Шевчук Олена Петрівна');
    expect(name.isReadOnly, isTrue);
    expect(name.isRequired, isFalse);
    expect(name.meta.hint, _hint);
    expect(app.screen.focusedFieldName, 'lastName');

    await card.keys.shiftTab();
    expect(
      app.screen.focusedFieldName,
      'code',
      reason: 'the read-only name is skipped',
    );
    await card.keys.tab();
    expect(app.screen.focusedFieldName, 'lastName');
  }, variant: _desktop);

  FakeRpc quickRpc() => _rpc()
    ..onValue('meta.catalogTypes', _typesWithComputedCounterparty())
    ..onValue('doc.get', invoiceJson())
    ..on('catalog.new', _newFromTyped)
    ..on('catalog.save', (p) {
      final item = asJsonMap(p['item']);
      final data = asJsonMap(item['data']);
      // The server composes the name.
      return {
        ...item,
        'id': _newCpId,
        'type': p['type'],
        'name': '${data['lastName']} ${data['firstName']}',
        'deletionMark': false,
      };
    })
    ..on(
      'catalog.get',
      (p) =>
          [...counterparties, ...items].firstWhere((i) => i['id'] == p['id']),
    );

  testWidgets('the quick card leaves the name out; the typed surname and '
      'name are in their fields, the focus on the first empty required one', (
    tester,
  ) async {
    final rpc = quickRpc();
    final app = await _openQuick(tester, rpc, 'Шевчук');
    final screen = app.screen;
    final card = screen.card;
    expect(card, isShown);
    expect(rpc.lastParams('catalog.new')['name'], 'Шевчук');
    expect(card.showsField('name'), isFalse);
    expect(card.form.field('lastName').text, 'Шевчук');
    expect(card.form.field('firstName').text, '');
    expect(screen.focusedFieldName, 'firstName');
    // The server declares the patronymic in the quick card
    expect(card.showsField('middleName'), isTrue);

    // «Усі реквізити»: the name shows, read-only and empty until saved.
    await card.toggleAllFields();
    expect(card.form.name.isReadOnly, isTrue);
    expect(card.form.name.text, '');
    await card.toggleAllFields();

    // The typed text is the user's data: Esc asks before dropping it.
    await screen.keys.escape();
    final leave = screen.unsavedDialog(prefix: 'catalog-leave');
    expect(leave, isShown);
    await leave.stay();
    expect(card, isShown);

    await card.form.field('firstName').enterText('Олена');
    await card.form.saveAndClose();
    expect(card, isNotShown);
    final saved = asJsonMap(rpc.lastParams('catalog.save')['item']);
    expect(saved['name'] ?? '', '');
    expect(asJsonMap(saved['data'])['lastName'], 'Шевчук');
    expect(app.documentForm.field('counterparty').text, 'Шевчук Олена');
  });

  testWidgets('a surname and a name typed fill both fields', (tester) async {
    final rpc = quickRpc();
    final app = await _openQuick(tester, rpc, 'Шевчук Олена');
    final card = app.screen.card;
    expect(rpc.lastParams('catalog.new')['name'], 'Шевчук Олена');
    expect(card.form.field('lastName').text, 'Шевчук');
    expect(card.form.field('firstName').text, 'Олена');
    expect(card.showsField('name'), isFalse);
  });
}
