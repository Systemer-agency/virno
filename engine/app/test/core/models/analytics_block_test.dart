// The «Аналітика» block and «Адреса витрат» as form fields: the block becomes a
// field per type, named by the path of the server's errors; editing one writes
// back into the block; «Адреса витрат» shows each type once (a type that is a
// subconto of the account is its subconto field); the default of a type says
// where it came from.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/documents/analytics_grid_source.dart';
import 'package:oblik/features/documents/document_editor.dart';

import '../../support/fixtures.dart';

AnalyticsField _type(
  String code,
  String label, {
  List<(String, Presence)> accounts = const [],
}) => AnalyticsField.fromJson({
  'analyticType': code,
  'label': label,
  'labelMany': label,
  'values': {
    'source': 'OWN_LIST',
    'catalog': 'analytic_object',
    'subtype': code,
  },
  'accounts': [
    for (final (mask, p) in accounts)
      {'mask': mask, 'presence': p.wire, 'role': 'DIMENSION'},
  ],
  // As the server decides it: each account of the chart goes by the most
  // specific mask that covers it.
  'presenceByAccount': [
    for (final account in _chart)
      if (_covering(accounts, account) case final Presence p)
        {'account': account, 'presence': p.wire},
  ],
});

/// The accounts of the chart that the fixtures name.
const _chart = ['23', '91', '92', '93', '701', '702', '703'];

/// The presence of the most specific mask covering [account].
Presence? _covering(List<(String, Presence)> masks, String account) {
  (String, Presence)? best;
  for (final m in masks) {
    if (!account.startsWith(m.$1)) continue;
    if (best == null || m.$1.length > best.$1.length) best = m;
  }
  return best?.$2;
}

const _block = FieldMeta(
  name: 'analytics',
  label: 'Аналітика',
  kind: FieldKind.analytics,
);
const _address = FieldMeta(
  name: 'costAddress',
  label: 'Рахунок витрат',
  kind: FieldKind.costAddress,
  required: true,
);
const _counterparty = FieldMeta(
  name: 'counterparty',
  label: 'Контрагент',
  kind: FieldKind.ref,
);

final _blocks = AnalyticsBlocks([
  _type('projects.project', 'Проєкт', accounts: [('92', Presence.required)]),
  _type('division', 'Підрозділ', accounts: [('9', Presence.allowed)]),
  _type('user.t1', 'Канал', accounts: [('92', Presence.forbidden)]),
]);

const _accounts = {
  '92': AccountMeta(code: '92', name: 'Адміністративні витрати'),
  '91': AccountMeta(
    code: '91',
    name: 'Загальновиробничі витрати',
    subconto: ['division'],
  ),
};
const _kinds = {
  'division': SubcontoKind(
    code: 'division',
    label: 'Підрозділи',
    refType: 'division',
  ),
};

/// Checks that [edit] is the edit of [field] to [value] (a record compares its
/// maps by identity). [path] is what `doc.recalculate {changed}` names: the
/// type, not the whole block.
void _expectEdit(
  ({String field, Object? value, String path})? edit,
  String field,
  Object? value, {
  required String path,
}) {
  expect(edit?.field, field);
  expect(edit?.value, value);
  expect(edit?.path, path);
}

void main() {
  group('the block «Аналітика»', () {
    test('is a field per type, by the path of the errors', () {
      final fields = _blocks.expand([_counterparty, _block]);
      expect(
        [for (final f in fields) f.name],
        [
          'counterparty',
          'analytics.projects.project',
          'analytics.division',
          'analytics.user.t1',
        ],
      );
      final project = fields[1];
      expect(project.label, 'Проєкт');
      expect(project.kind, FieldKind.ref);
      expect(project.refType, 'analytic_object');
      expect(project.subtype, 'projects.project');
    });

    test('several blocks of one form: the label names the block', () {
      const dr = FieldMeta(
        name: 'drAnalytics',
        label: 'Аналітика Дт',
        kind: FieldKind.analytics,
      );
      const cr = FieldMeta(
        name: 'crAnalytics',
        label: 'Аналітика Кт',
        kind: FieldKind.analytics,
      );
      final columns = _blocks.expandColumns([dr, cr]);
      expect(columns.first.name, 'drAnalytics.projects.project');
      expect(columns.first.label, 'Аналітика Дт: Проєкт');
      expect(
        columns
            .firstWhere((f) => f.name == 'crAnalytics.projects.project')
            .label,
        'Аналітика Кт: Проєкт',
      );
      // One block: the name of the type alone.
      expect(_blocks.expandColumns([dr]).first.label, 'Проєкт');
    });

    test('the choice of a field of a type names its block', () {
      expect(
        AnalyticsBlocks.fieldOfChoice([
          _counterparty,
          _block,
        ], 'analytics.projects.project'),
        'analytics',
      );
      expect(
        AnalyticsBlocks.fieldOfChoice([
          _address,
        ], 'costAddress.analytics.division'),
        'costAddress',
      );
      expect(
        AnalyticsBlocks.fieldOfChoice([_counterparty, _block], 'counterparty'),
        'counterparty',
      );
    });

    test('no type — no field', () {
      expect(AnalyticsBlocks.none.expand([_counterparty, _block]), [
        _counterparty,
      ]);
      expect(AnalyticsBlocks.none.expandColumns([_block]), isEmpty);
    });

    test('the values under the names of the fields, with their names', () {
      final values = {
        'analytics': {'projects.project': 'p1', 'division': 'd1'},
        r'analytics.division$': 'Цех 1',
      };
      final flat = _blocks.flatten(values, [
        _block,
      ], names: (id) => id == 'p1' ? 'Сонячна станція' : null);
      expect(flat['analytics.projects.project'], 'p1');
      expect(flat[r'analytics.projects.project$'], 'Сонячна станція');
      // The name the form put wins over a lookup.
      expect(flat[r'analytics.division$'], 'Цех 1');
      expect(flat['analytics'], values['analytics']);
      // A body without a block stays the same object.
      final plain = {'counterparty': 'c1'};
      expect(identical(_blocks.flatten(plain, [_counterparty]), plain), isTrue);
    });

    test('an edit of a type goes back into the block, the others kept', () {
      final values = {
        'analytics': {'projects.project': 'p1'},
      };
      _expectEdit(
        AnalyticsBlocks.assign(values, [_block], 'analytics.division', 'd1'),
        'analytics',
        {'projects.project': 'p1', 'division': 'd1'},
        path: 'analytics.division',
      );
      // An emptied type leaves the block; removing the last one empties the
      // block.
      _expectEdit(
        AnalyticsBlocks.assign(
          values,
          [_block],
          'analytics.projects.project',
          null,
        ),
        'analytics',
        null,
        // The path names the type taken away, not the block: this is how the
        // server tells it from a typed value (a value derived from a cost
        // object goes with it).
        path: 'analytics.projects.project',
      );
      // Not a field of a block.
      expect(
        AnalyticsBlocks.assign(values, [_block], 'counterparty', 'c1'),
        isNull,
      );
    });

    test('the values without a name are read once by their catalog', () {
      expect(
        _blocks.unnamed(
          {
            'analytics': {'projects.project': 'p1', 'division': 'd1'},
            r'analytics.division$': 'Цех 1',
          },
          [_block],
        ),
        [(catalog: 'analytic_object', id: 'p1')],
      );
    });
  });

  group('«Адреса витрат»', () {
    test('the account, then the types the rules let on it: required where '
        'a rule requires, none forbidden', () {
      final fields = _blocks.expand(
        [_address],
        values: {
          'costAddress': {'account': '92'},
        },
        accounts: _accounts,
        kinds: _kinds,
      );
      expect(
        [for (final f in fields) f.name],
        [
          'costAddress.account',
          'costAddress.analytics.projects.project',
          'costAddress.analytics.division',
        ],
      );
      expect(fields[0].kind, FieldKind.account);
      expect(fields[0].required, isTrue);
      expect(fields[1].required, isTrue);
      expect(fields[2].required, isFalse);
    });

    test('a type that is a subconto of the account is its subconto field, '
        'once', () {
      final fields = _blocks.expand(
        [_address],
        values: {
          'costAddress': {'account': '91'},
        },
        accounts: _accounts,
        kinds: _kinds,
      );
      expect(
        [for (final f in fields) f.name],
        ['costAddress.account', 'costAddress.analytics.division'],
      );
      expect(fields[1].label, 'Аналітика 1: Підрозділи');
      expect(fields[1].refType, 'division');
    });

    test('the parts the address declares are its fields: their labels, '
        'hints and choice where the account keeps the kind', () {
      const address = FieldMeta(
        name: 'expense',
        label: 'Рахунок витрат',
        kind: FieldKind.costAddress,
        parts: [
          FieldMeta(
            name: 'account',
            label: 'Рахунок витрат',
            kind: FieldKind.account,
            hint: '23, 91, 92, 93 або 94x',
          ),
          FieldMeta(
            name: 'analytics.division',
            label: 'Підрозділ',
            kind: FieldKind.ref,
            refType: 'division',
            hint: 'Підрозділ, на який віднесено витрати',
          ),
        ],
      );
      final header = _blocks.expand(
        [address],
        values: {
          'expense': {'account': '91'},
        },
        accounts: _accounts,
        kinds: _kinds,
      );
      expect(
        [for (final f in header) (f.name, f.label)],
        [
          ('expense.account', 'Рахунок витрат'),
          ('expense.analytics.division', 'Підрозділ'),
        ],
      );
      expect(header[0].hint, '23, 91, 92, 93 або 94x');
      expect(header[1].hint, 'Підрозділ, на який віднесено витрати');
      // A row: each kind gets its own column of the part instead of «Аналітика
      // 1–3»; the kind is also a type of the organization, with the same column
      // on every account.
      final columns = _blocks.expandColumns([address], accounts: _accounts);
      expect(
        [for (final c in columns) c.name],
        [
          'expense.account',
          'expense.analytics.division',
          'expense.analytics.projects.project',
          'expense.analytics.user.t1',
        ],
      );
      expect(columns[1].label, 'Підрозділ');
      expect(columns[1].visibleWhen, isNull);
    });

    test('without an account — the account only', () {
      expect(
        [
          for (final f in _blocks.expand([_address], accounts: _accounts))
            f.name,
        ],
        ['costAddress.account'],
      );
    });

    test('a new account drops the subconto values the new one lacks', () {
      final values = {
        'costAddress': {
          'account': '91',
          'analytics': {'division': 'd1', 'projects.project': 'p1'},
        },
      };
      _expectEdit(
        AnalyticsBlocks.assign(
          values,
          [_address],
          'costAddress.account',
          '92',
          accounts: _accounts,
        ),
        'costAddress',
        {
          'account': '92',
          'analytics': {'projects.project': 'p1'},
        },
        path: 'costAddress.account',
      );
    });

    test('a type that is a subconto of the account of a row shows once: '
        'its own column is blank in that row', () {
      final columns = _blocks.expandColumns([_address], accounts: _accounts);
      final division = columns.firstWhere(
        (f) => f.name == 'costAddress.analytics.division',
      );
      // On 91 «Підрозділ» is the subconto, so the column «Субконто 1» holds it.
      expect(
        division.visibleWhen!.holdsIn({'costAddress.account': '91'}),
        isFalse,
      );
      expect(
        division.visibleWhen!.holdsIn({'costAddress.account': '92'}),
        isTrue,
      );
      expect(division.visibleWhen!.holdsIn(const {}), isTrue);
      // No account has «Проєкт» as a subconto, so it is always shown.
      expect(
        columns
            .firstWhere(
              (f) => f.name == 'costAddress.analytics.projects.project',
            )
            .visibleWhen,
        isNull,
      );
    });

    test('a column of a subconto of the row follows its account', () {
      final columns = _blocks.expandColumns([_address]);
      expect(columns[1].name, 'costAddress.s1');
      expect(columns[1].subcontoOf?.accountField, 'costAddress.account');
      final row = {
        'costAddress': {
          'account': '91',
          'analytics': {'division': 'd1'},
        },
      };
      final flat = _blocks.flatten(row, [_address], accounts: _accounts);
      expect(flat['costAddress.account'], '91');
      expect(flat['costAddress.s1'], 'd1');
      _expectEdit(
        AnalyticsBlocks.assign(
          row,
          [_address],
          'costAddress.s1',
          'd2',
          accounts: _accounts,
        ),
        'costAddress',
        {
          'account': '91',
          'analytics': {'division': 'd2'},
        },
        // The subconto of the account is the type it holds, as in the body.
        path: 'costAddress.analytics.division',
      );
    });

    test('the server names the values by their path: no card is read, the '
        'columns of the kind and of the subconto show the name', () {
      final item = FieldMeta.fromJson({
        'name': 'expense',
        'label': 'Рахунок витрат',
        'kind': 'COST_ADDRESS',
        'parts': [
          {'name': 'account', 'label': 'Рахунок витрат', 'kind': 'ACCOUNT'},
          {
            'name': 'analytics.expense_item',
            'label': 'Стаття витрат',
            'kind': 'REF',
            'refType': 'expense_item',
          },
        ],
      });
      final row = {
        'expense': {
          'account': '93',
          'analytics': {'expense_item': 'e1'},
        },
        r'expense$': '93, Відрядження',
        r'expense.analytics.expense_item$': 'Відрядження',
      };
      // The kind is no type of the organization («Відрядження» was shown by its
      // identifier).
      expect(_blocks.unnamed(row, [item]), isEmpty);
      final flat = _blocks.flatten(
        row,
        [item],
        accounts: const {
          '93': AccountMeta(
            code: '93',
            name: 'Витрати на збут',
            subconto: ['expense_item'],
          ),
        },
      );
      expect(flat[r'expense.analytics.expense_item$'], 'Відрядження');
      expect(flat[r'expense.s1$'], 'Відрядження');
      // A value the server has not named yet is read from the catalog of the
      // part.
      row.remove(r'expense.analytics.expense_item$');
      expect(_blocks.unnamed(row, [item]), [
        (catalog: 'expense_item', id: 'e1'),
      ]);
    });

    // `wage_address`: the division of the wages is the personnel one, so the
    // address declares it a hidden part.
    final wage = FieldMeta.fromJson({
      'name': 'expense',
      'label': 'Рахунок витрат',
      'kind': 'COST_ADDRESS',
      'parts': [
        {'name': 'account', 'label': 'Рахунок витрат', 'kind': 'ACCOUNT'},
        {
          'name': 'analytics.division',
          'label': 'Підрозділ',
          'kind': 'REF',
          'refType': 'division',
          'hint': 'З кадрових даних',
          'hidden': true,
        },
      ],
    });

    test('a kind the address hides is no field: neither the subconto of the '
        'account nor the type of R the rules keep on it', () {
      String names(String account) => [
        for (final f in _blocks.expand(
          [wage],
          values: {
            'expense': {'account': account},
          },
          accounts: _accounts,
          kinds: _kinds,
        ))
          f.name,
      ].join(' ');
      // 91 has «Підрозділ» as its subconto
      expect(names('91'), isNot(contains('expense.analytics.division')));
      // The rules keep «Підрозділ» on 9…, «Проєкт» on 92.
      expect(names('92'), isNot(contains('expense.analytics.division')));
      expect(names('92'), contains('expense.analytics.projects.project'));
    });

    test('a kind the address hides is no column of a row', () {
      final columns = [
        for (final f in _blocks.expandColumns([wage], accounts: _accounts))
          f.name,
      ];
      expect(columns, isNot(contains('expense.analytics.division')));
      expect(columns, contains('expense.analytics.projects.project'));
    });
  });

  group('the source of a default', () {
    test('the hint by the path of the state of the field', () {
      expect(
        AnalyticsDefault.hintsFrom({
          'analytics.projects.project': {
            'source': 'FIELD',
            'label': 'з поля «Договір»',
          },
          // Without words from the server there is no hint (the client invents
          // none).
          'services.0.analytics.division': {'source': 'RULE', 'label': ''},
          'goods[2].analytics.user.t1': {
            'source': 'COST_OBJECT',
            'label': 'з об\'єкта витрат «Цех 1»',
          },
        }),
        {
          'analytics.projects.project': 'з поля «Договір»',
          'goods/2/analytics.user.t1': 'з об\'єкта витрат «Цех 1»',
        },
      );
    });

    test('the document shows it as the hint of the state of the field', () {
      final doc = Document.fromJson({
        ...invoiceJson(),
        'analyticsDefaults': {
          'analytics.projects.project': {
            'source': 'FIELD',
            'label': 'з поля «Договір»',
          },
        },
      });
      expect(
        doc.fieldStates.stateOf('analytics.projects.project').hint,
        'з поля «Договір»',
      );
      // The server's answer is not sent back with the body.
      expect(doc.toJson().containsKey('analyticsDefaults'), isFalse);
    });
  });

  test('the editor puts an edit of a type into the block of the row and '
      'keeps the name of the value', () async {
    final meta = DocumentTypeMeta.fromJson({
      ...salesInvoiceMeta,
      'tables': [
        {
          'name': 'goods',
          'label': 'Товари',
          'fields': [
            {'name': 'item', 'label': 'Номенклатура', 'kind': 'REF'},
            {'name': 'analytics', 'label': 'Аналітика', 'kind': 'ANALYTICS'},
          ],
        },
      ],
    });
    final rpc = standardRpc()..onValue('doc.get', invoiceJson());
    final editor = DocumentEditor(api: LedgerApi(rpc), meta: meta);
    addTearDown(editor.dispose);
    await editor.loadExisting(invoiceId);
    expect(
      editor.setBlockField(
        'goods',
        0,
        'analytics.projects.project',
        'p1',
        repr: 'Сонячна станція',
        commit: false,
      ),
      isTrue,
    );
    final row = editor.doc!.rows('goods')[0];
    expect(row['analytics'], {'projects.project': 'p1'});
    expect(row[r'analytics.projects.project$'], 'Сонячна станція');
    expect(editor.blockNames['p1'], 'Сонячна станція');
    // `changed` names the type, not the whole block (the
    // server tells a cost object taken away from a value typed)
    expect(editor.changedPaths, ['goods[0].analytics.projects.project']);
    // Another value without a text (typed by its code) never keeps the name of
    // the old one.
    editor.setBlockField(
      'goods',
      0,
      'analytics.projects.project',
      'p2',
      commit: false,
    );
    expect(
      editor.doc!.rows('goods')[0][r'analytics.projects.project$'],
      isNull,
    );
    editor.setBlockField(
      'goods',
      0,
      'analytics.projects.project',
      'p1',
      commit: false,
    );
    expect(
      editor.doc!.rows('goods')[0][r'analytics.projects.project$'],
      'Сонячна станція',
    );
    // This is not a field of a block but the editor's own cell.
    expect(
      editor.setBlockField('goods', 0, 'item', 'x', commit: false),
      isFalse,
    );
    // The choice of a type's column names the block that the server knows.
    final source = AnalyticsGridSource(
      editor: editor,
      table: meta.table('goods')!,
      blocks: _blocks,
      names: (_) => null,
    );
    expect(
      source.view.fields.map((f) => f.name),
      contains('analytics.projects.project'),
    );
    expect(
      source.choiceFor('goods', 0, 'analytics.projects.project').field,
      'analytics',
    );
    expect(source.choiceFor('goods', 0, 'item').field, 'item');
    final sent = asJsonMap(editor.doc!.toJson()['tables']);
    expect(asJsonMap(asJsonList(sent['goods'])[0])['analytics'], {
      'projects.project': 'p1',
    });
  });
}
