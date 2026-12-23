// Tests the «Аналітика» block of a document. The metadata know only the block
// (`kind: ANALYTICS` of the header and of a row); the types it shows are the
// fields of `analytics.field.list` for the organization on the date of the
// document. Each type is a header field and a row column headed by its name,
// and its value is chosen among the objects of the type. A server error at the
// path of the type (`goods[0].analytics.projects.project`) puts the cursor into
// its cell, and a value the document took by default says where it came from.
// With no type switched on there is no field and no column, and the form is
// unchanged. An edit names the type it changed in `doc.recalculate {changed}`,
// not the whole block, so the server can tell a cost object that was taken away
// (the value derived from it goes, even in a draft not yet saved) from a value
// that was typed (it stays).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Size;
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _project = '0192f000-0000-7000-8000-0000000000b1';
const _stage = '0192f000-0000-7000-8000-0000000000b2';

/// The sales invoice with the block of its header and of its goods.
final _meta = <String, Object?>{
  ...salesInvoiceMeta,
  'fields': [
    ...asJsonList(salesInvoiceMeta['fields']),
    {'name': 'analytics', 'label': 'Аналітика', 'kind': 'ANALYTICS'},
  ],
  'tables': [
    for (final t in asJsonList(salesInvoiceMeta['tables']))
      if (asJsonMap(t)['name'] == 'goods')
        {
          ...asJsonMap(t),
          'fields': [
            ...asJsonList(asJsonMap(t)['fields']),
            {
              'name': 'analytics',
              'label': 'Аналітика',
              'kind': 'ANALYTICS',
              'split': true,
            },
          ],
        }
      else
        t,
  ],
};

/// «Проєкт»: a type with its own list of values (the type's analytic objects).
const _projectType = <String, Object?>{
  'analyticType': 'projects.project',
  'label': 'Проєкт',
  'labelMany': 'Проєкти',
  'values': {
    'source': 'OWN_LIST',
    'catalog': 'analytic_object',
    'subtype': 'projects.project',
    'hierarchy': false,
  },
  'costObject': false,
  'accounts': [
    {'mask': '70', 'presence': 'REQUIRED', 'role': 'DIMENSION'},
  ],
};

JsonMap _doc({JsonMap? defaults}) {
  final d = invoiceJson();
  final goods = asJsonList(asJsonMap(d['tables'])['goods']);
  return {
    ...d,
    'header': {
      ...asJsonMap(d['header']),
      'analytics': {'projects.project': _project},
      // The server names the block as a whole.
      r'analytics$': 'Сонячна станція',
    },
    'tables': {
      ...asJsonMap(d['tables']),
      'goods': [
        for (final r in goods)
          {
            ...asJsonMap(r),
            'analytics': {'projects.project': _stage},
          },
      ],
    },
    'analyticsDefaults': ?defaults,
  };
}

FakeRpc _rpc({
  List<JsonMap> types = const [_projectType],
  JsonMap? defaults,
  RpcException? refusal,
}) {
  final calls = <JsonMap>[];
  final rpc = standardRpc()
    ..onValue('meta.documentTypes', [_meta])
    ..onValue('doc.get', _doc(defaults: defaults))
    ..onValue('doc.movements.get', movementsJson)
    ..on('analytics.field.list', (p) {
      calls.add(asJsonMap(p));
      return {
        'org': orgId,
        'date': p['date'],
        'fields': types,
        'blocks': [
          {'field': 'analytics', 'kind': 'ANALYTICS', 'split': false},
          {
            'table': 'goods',
            'field': 'analytics',
            'kind': 'ANALYTICS',
            'split': true,
          },
        ],
      };
    })
    ..on(
      'catalog.get',
      (p) => {
        'id': p['id'],
        'type': p['type'],
        'code': '',
        'name': p['id'] == _project ? 'Сонячна станція' : 'Етап 1',
        'data': <String, Object?>{},
      },
    );
  if (refusal != null) rpc.onError('doc.save', refusal);
  return rpc;
}

const _web = '0192f000-0000-7000-8000-0000000000c1';
const _mobile = '0192f000-0000-7000-8000-0000000000c2';

/// «Проєкт» that may be a cost object.
final _costProject = <String, Object?>{
  for (final e in _projectType.entries)
    e.key: e.key == 'costObject' ? true : e.value,
};

/// «Напрям», derived from the cost object of its block (`user.t2`).
const _direction = <String, Object?>{
  'analyticType': 'user.t2',
  'label': 'Напрям',
  'labelMany': 'Напрями',
  'values': {
    'source': 'OWN_LIST',
    'catalog': 'analytic_object',
    'subtype': 'user.t2',
    'hierarchy': false,
  },
  'costObject': false,
  'accounts': <Object?>[],
};

const _names = {
  _project: 'Сонячна станція',
  _stage: 'Етап 1',
  _web: 'Веб',
  _mobile: 'Мобільні',
};

/// A new draft (`doc.new`, never saved): its header block has the project and
/// the direction derived from it, and its goods row has the row's project and
/// that project's direction.
JsonMap _draft() {
  final d = invoiceJson(id: null);
  final goods = asJsonList(asJsonMap(d['tables'])['goods']);
  return {
    ...d,
    'header': {
      ...asJsonMap(d['header']),
      'analytics': {'projects.project': _project, 'user.t2': _web},
    },
    'tables': {
      ...asJsonMap(d['tables']),
      'goods': [
        for (final r in goods)
          {
            ...asJsonMap(r),
            'analytics': {'projects.project': _stage, 'user.t2': _web},
          },
      ],
    },
  };
}

/// Applies the server's rule (`doc::clear_dropped_derived`) to the block
/// `analytics` of [values]: when the cost object named in [changed]
/// (`<prefix>analytics.projects.project`) is gone from the block, the derived
/// type that [changed] does not name goes too.
void _dropDerived(JsonMap values, String prefix, Set<String> changed) {
  final block = {...asJsonMap(values['analytics'] ?? const {})};
  if (changed.contains('${prefix}analytics.projects.project') &&
      !block.containsKey('projects.project') &&
      !changed.contains('${prefix}analytics.user.t2')) {
    block.remove('user.t2');
  }
  values['analytics'] = block.isEmpty ? null : block;
}

/// `doc.recalculate` of the draft as the server answers it.
JsonMap _recalcDraft(Object? params) {
  final p = asJsonMap(params);
  final changed = {for (final c in asJsonList(p['changed'])) '$c'};
  final doc = recalcInvoice(asJsonMap(p['doc']));
  final header = {...asJsonMap(doc['header'])};
  _dropDerived(header, '', changed);
  final tables = {...asJsonMap(doc['tables'])};
  final goods = [
    for (final r in asJsonList(tables['goods'])) {...asJsonMap(r)},
  ];
  for (var i = 0; i < goods.length; i++) {
    _dropDerived(goods[i], 'goods[$i].', changed);
  }
  tables['goods'] = goods;
  return {...doc, 'header': header, 'tables': tables};
}

FakeRpc _draftRpc() {
  final rpc = _rpc(types: [_costProject, _direction]);
  // The standard lists (organizations…) and the values of the types.
  final lists = rpc.handlerOf('catalog.list')!;
  rpc
    ..onValue('doc.new', _draft())
    ..on('doc.recalculate', _recalcDraft)
    ..on(
      'catalog.get',
      (p) => {
        'id': p['id'],
        'type': p['type'],
        'code': '',
        'name': _names[p['id']] ?? '',
        'data': <String, Object?>{},
      },
    )
    ..on('catalog.list', (p) {
      if (p['type'] != 'analytic_object') return lists(p);
      final search = '${p['search'] ?? ''}'.toLowerCase();
      return page([
        for (final id in [_web, _mobile])
          if (_names[id]!.toLowerCase().contains(search))
            {
              'id': id,
              'code': '',
              'name': _names[id],
              'isGroup': false,
              'parent': null,
              'deletionMark': false,
              'data': <String, Object?>{},
            },
      ]);
    });
  return rpc;
}

List<String> _changedOf(FakeRpc rpc) => [
  for (final c in asJsonList(rpc.lastParams('doc.recalculate')['changed']))
    '$c',
];

Future<DocumentFormHarness> _openDraft(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: '/documents/new/trade.sales_invoice',
    window: const Size(1600, 1000),
  );
  return app.harness(DocumentFormHarness.kind);
}

Future<DocumentFormHarness> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: '/documents/$invoiceId',
    window: const Size(1600, 1000),
  );
  return app.harness(DocumentFormHarness.kind);
}

void main() {
  testWidgets('a type of the organization is a field of the header and a '
      'column of the rows, named by the type, with the names of the values', (
    tester,
  ) async {
    final form = await _open(tester, _rpc());
    final project = form.field('analytics.projects.project');
    expect(project.exists, isTrue);
    expect(project.label, 'Проєкт');
    // A value from the type's own list: the objects of «Проєкт».
    expect(project.meta.refType, 'analytic_object');
    expect(project.meta.subtype, 'projects.project');
    expect(project.text, 'Сонячна станція');
    // The block as a whole is not a separate field.
    expect(form.field('analytics').exists, isFalse);

    final goods = form.table('goods');
    expect(goods.columns, contains('Проєкт'));
    expect(goods.cellTextOf(0, 'Проєкт'), 'Етап 1');
  });

  testWidgets('no type switched on: no field, no column', (tester) async {
    final form = await _open(tester, _rpc(types: const []));
    expect(form.field('analytics.projects.project').exists, isFalse);
    expect(form.field('analytics').exists, isFalse);
    expect(form.table('goods').columns, isNot(contains('Проєкт')));
  });

  testWidgets('a value taken by default says where it came from', (
    tester,
  ) async {
    final form = await _open(
      tester,
      _rpc(
        defaults: {
          'analytics.projects.project': {
            'source': 'FIELD',
            'label': 'з поля «Договір»',
          },
        },
      ),
    );
    expect(
      form.field('analytics.projects.project').stateHint,
      'з поля «Договір»',
    );
  });

  testWidgets('an error of a type in a row puts the cursor into its cell', (
    tester,
  ) async {
    final form = await _open(
      tester,
      _rpc(
        refusal: const RpcException(
          code: RpcErrorCode.validation,
          message: 'Документ не може бути проведений',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'goods[0].analytics.projects.project',
                'message': 'Рахунок 702: вкажіть «Проєкт»',
              },
            ],
          },
        ),
      ),
    );
    await form.postButton.tap();
    await form.settle();
    final goods = form.table('goods');
    expect(goods.hasFocus, isTrue);
    expect(goods.currentCell.$1, 0);
    expect(goods.currentColumn, startsWith('Проєкт'));
    // The message appears at the cell, not in the banner.
    expect(form.errorNote.details, isEmpty);
  });

  testWidgets('a cost object taken away in a draft not yet saved takes away '
      'the value derived from it: the form names the type, not the block', (
    tester,
  ) async {
    final rpc = _draftRpc();
    final form = await _openDraft(tester, rpc);
    final direction = form.field('analytics.user.t2');
    expect(direction.text, 'Веб');

    await form.field('analytics.projects.project').clear();
    await form.settle();
    expect(_changedOf(rpc), ['analytics.projects.project']);
    expect(direction.text, isEmpty);
    expect(form.field('analytics.projects.project').text, isEmpty);
  });

  testWidgets('a value typed in a draft stays: its type is what changed', (
    tester,
  ) async {
    final rpc = _draftRpc();
    final form = await _openDraft(tester, rpc);
    await form.field('analytics.projects.project').clear();
    await form.settle();
    final direction = form.field('analytics.user.t2');
    expect(direction.text, isEmpty);

    await direction.focus();
    await form.keys.typeText('моб');
    await form.awaitRefSuggest();
    await form.keys.enter();
    await form.settle();
    expect(_changedOf(rpc), ['analytics.user.t2']);
    final sent = asJsonMap(
      asJsonMap(rpc.lastParams('doc.recalculate')['doc'])['header'],
    );
    expect(sent['analytics'], {'user.t2': _mobile});
    expect(direction.text, 'Мобільні');
  });

  testWidgets('a cost object taken away from a row of a draft: the path of '
      'the type in the row; the direction of the row goes, the header keeps '
      'its own', (tester) async {
    final rpc = _draftRpc();
    final form = await _openDraft(tester, rpc);
    final goods = form.table('goods');
    expect(goods.cellTextOf(0, 'Напрям'), 'Веб');
    await goods.focusCell(0, 'Проєкт');
    await goods.keys.clear();
    await form.settle();
    expect(_changedOf(rpc), ['goods[0].analytics.projects.project']);
    expect(goods.cellTextOf(0, 'Напрям'), isEmpty);
    expect(form.field('analytics.user.t2').text, 'Веб');
  });

  testWidgets('an error of a type of the header stands under its field', (
    tester,
  ) async {
    final form = await _open(
      tester,
      _rpc(
        refusal: const RpcException(
          code: RpcErrorCode.validation,
          message: 'Документ не може бути проведений',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'analytics.projects.project',
                'message': 'Вид аналітики «Проєкт» не ведеться на 15.03.2026',
              },
            ],
          },
        ),
      ),
    );
    await form.postButton.tap();
    await form.settle();
    final project = form.field('analytics.projects.project');
    expect(project.hasFocus, isTrue);
    expect(form.errorNote.details, isEmpty);
  });
}
