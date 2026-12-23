import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_params.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// «Деталізація 1–3» of the trial balance as the server describes it:
/// an enum of every subconto kind with `subcontoKindsOf`.
const _kinds = [
  {'value': 'counterparty', 'label': 'Контрагенти'},
  {'value': 'item', 'label': 'Номенклатура'},
  {'value': 'warehouse', 'label': 'Склади'},
  {'value': 'bank_account', 'label': 'Банківські рахунки'},
  {'value': 'cash_flow_item', 'label': 'Статті руху грошових коштів'},
];

final _trialBalance = <String, Object?>{
  'code': 'trial_balance',
  'label': 'Оборотно-сальдова відомість',
  'module': 'engine',
  'params': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
      'required': true,
    },
    {'name': 'from', 'label': 'Період з', 'kind': 'DATE', 'required': true},
    {'name': 'to', 'label': 'по', 'kind': 'DATE', 'required': true},
    {'name': 'account', 'label': 'Рахунок', 'kind': 'ACCOUNT'},
    for (final n in [1, 2, 3])
      {
        'name': 'detail$n',
        'label': 'Деталізація $n',
        'kind': 'ENUM',
        'subcontoKindsOf': 'account',
        'enumValues': _kinds,
      },
    {
      'name': 'bySubconto',
      'label': 'Рівнів субконто (0–3)',
      'kind': 'INT',
      'hidden': true,
    },
  ],
};

final _accounts = [
  {
    'code': '31',
    'name': 'Рахунки в банках',
    'kind': 'A',
    'subconto': ['bank_account', 'cash_flow_item'],
    'isLeaf': false,
  },
  {
    'code': '311',
    'name': 'Поточні рахунки в національній валюті',
    'kind': 'A',
    'parentCode': '31',
    'subconto': ['bank_account', 'cash_flow_item'],
  },
  {
    'code': '28',
    'name': 'Товари',
    'kind': 'A',
    'subconto': <String>[],
    'isLeaf': false,
  },
  {
    'code': '281',
    'name': 'Товари на складі',
    'kind': 'A',
    'parentCode': '28',
    'subconto': ['item', 'warehouse'],
  },
  {
    'code': '361',
    'name': 'Розрахунки з вітчизняними покупцями',
    'kind': 'AP',
    'parentCode': '36',
    'subconto': ['counterparty'],
  },
];

ReportMeta get _meta => ReportMeta.fromJson(_trialBalance);

/// The types of the build beyond the subconto kinds: «Об'єкт
/// витрат» and a type of a module.
const _buildTypes = [
  {'value': 'cost_object', 'label': 'Об\'єкт витрат'},
  {'value': 'hr.division', 'label': 'Підрозділи'},
];

/// A trial balance whose detail reads any analytic type (`analytic_detail`):
/// `analyticTypes` with the types of the build.
final _trialBalanceByAnalytics = <String, Object?>{
  ..._trialBalance,
  'params': [
    for (final p in _trialBalance['params']! as List<Object?>)
      if ((p! as Map<String, Object?>)['subcontoKindsOf'] != null)
        {
          ...p as Map<String, Object?>,
          'analyticTypes': true,
          'enumValues': [..._kinds, ..._buildTypes],
        }
      else
        p,
  ],
};

ReportMeta get _metaByAnalytics =>
    ReportMeta.fromJson(_trialBalanceByAnalytics);

/// 92 «Адміністративні витрати» defines no subconto kinds.
const _account92 = {
  'code': '92',
  'name': 'Адміністративні витрати',
  'kind': 'A',
  'subconto': <String>[],
};

/// The organization's types on the date (`analytics.field.list`): a type of a
/// module and the user's «Проєкт».
const _orgTypes = {'hr.division': 'Підрозділи', 'user.t1': 'Проєкт'};

ReportFormContext get _ctxByAnalytics => ReportFormContext(
  accounts: {
    for (final a in [..._accounts, _account92])
      a['code']! as String: AccountMeta.fromJson(a),
  },
  kinds: {
    for (final k in _kinds)
      k['value']!: SubcontoKind(code: k['value']!, label: k['label']!),
  },
  analyticTypes: _orgTypes,
);

List<FieldMeta> _detailsByAnalytics(JsonMap params) => [
  for (final f in reportFormFields(
    _metaByAnalytics.params,
    params,
    _ctxByAnalytics,
  ))
    if (f.name.startsWith('detail')) f,
];

ReportFormContext get _ctx => ReportFormContext(
  accounts: {
    for (final a in _accounts) a['code']! as String: AccountMeta.fromJson(a),
  },
);

List<String> _choices(FieldMeta f) => [for (final e in f.enumValues) e.label];

List<FieldMeta> _details(JsonMap params) => [
  for (final f in reportFormFields(_meta.params, params, _ctx))
    if (f.name.startsWith('detail')) f,
];

void main() {
  group('reportFormFields: «Деталізація»', () {
    test('offers only the kinds of the chosen account, in its order', () {
      final details = _details({'account': '311'});
      // 311 has two kinds: two levels of the detail, no third
      expect([for (final f in details) f.name], ['detail1', 'detail2']);
      for (final f in details) {
        expect(_choices(f), [
          'Банківські рахунки',
          'Статті руху грошових коштів',
        ]);
      }
    });

    test('a group account offers the kinds of its sub-accounts', () {
      final details = _details({'account': '28'});
      expect(details.length, 2);
      expect(_choices(details.first), ['Номенклатура', 'Склади']);
    });

    test('an account with one kind has one level', () {
      final details = _details({'account': '361'});
      expect([for (final f in details) f.name], ['detail1']);
      expect(_choices(details.single), ['Контрагенти']);
    });

    test('without an account every kind on all three levels', () {
      final details = _details(const {});
      expect(details.length, 3);
      expect(details.first.enumValues.length, _kinds.length);
    });

    test('the old «Рівнів субконто» is not a field of the form', () {
      final names = [
        for (final f in reportFormFields(_meta.params, {
          'account': '311',
        }, _ctx))
          f.name,
      ];
      expect(names, isNot(contains('bySubconto')));
    });

    test('by the analytics of a posting: 92 without subconto offers «Об\'єкт '
        'витрат», the types of the modules and of the organization on all '
        'three levels', () {
      final details = _detailsByAnalytics({'account': '92'});
      expect(
        [for (final f in details) f.name],
        ['detail1', 'detail2', 'detail3'],
      );
      for (final f in details) {
        expect(_choices(f), ['Об\'єкт витрат', 'Підрозділи', 'Проєкт']);
      }
    });

    test('by the analytics of a posting: the kinds of the account first, '
        'then the analytic types', () {
      final details = _detailsByAnalytics({'account': '311'});
      expect(details.length, 3);
      expect(_choices(details.first), [
        'Банківські рахунки',
        'Статті руху грошових коштів',
        'Об\'єкт витрат',
        'Підрозділи',
        'Проєкт',
      ]);
      expect(details.first.enumValues.last.value, 'user.t1');
    });

    test('by the analytics of a posting, no account: every type of the '
        'server and those of the organization', () {
      final details = _detailsByAnalytics(const {});
      expect(details.length, 3);
      expect(_choices(details.first), [
        for (final k in _kinds) k['label'],
        'Об\'єкт витрат',
        'Підрозділи',
        'Проєкт',
      ]);
    });

    test('a detail of subconto kinds only (no analyticTypes) stays with the '
        'kinds of the account: 92 has no level', () {
      final details = [
        for (final f in reportFormFields(_meta.params, {
          'account': '92',
        }, _ctxByAnalytics))
          if (f.name.startsWith('detail')) f,
      ];
      expect(details, isEmpty);
    });

    test('a new account resets the detail', () {
      expect(localDependents(_meta.params, 'account'), {
        'detail1',
        'detail2',
        'detail3',
      });
      expect(localDependents(_meta.params, 'detail1'), isEmpty);
    });
  });

  testWidgets('ОСВ по 311: «Деталізація 1» = «Статті руху грошових коштів» '
      'goes to report.run as the kind code', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.reports', [
        for (final r in reportsMeta)
          if (r['code'] != 'trial_balance') r,
        _trialBalance,
      ])
      ..onValue('meta.accounts', _accounts)
      ..onValue('report.run', {
        'title': 'Оборотно-сальдова відомість по рахунку 311',
        'columns': <Object?>[],
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/reports/trial_balance?account=311',
    );
    final report = app.harness(ReportViewerHarness.kind);
    expect(report.field('detail1'), isShown);
    expect(report.field('detail2'), isShown);
    expect(report.field('detail3'), isNotShown);

    final detail1 = report.field('detail1');
    await detail1.dropdown.open();
    expect(app.screen, hidesText('Контрагенти'));
    expect(app.screen, hidesText('Склади'));
    await detail1.choose('Статті руху грошових коштів');

    await report.run();
    final params = asJsonMap(rpc.lastParams('report.run')['params']);
    expect(params['account'], '311');
    expect(params['detail1'], 'cash_flow_item');
    expect(params.containsKey('detail2'), isFalse);
  });

  testWidgets('ОСВ по 92 by the analytics of a posting: F4 on «Деталізація 1» '
      'offers «Підрозділи» and the types of the organization; «Проєкт» goes '
      'to report.run as its code', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.reports', [
        for (final r in reportsMeta)
          if (r['code'] != 'trial_balance') r,
        _trialBalanceByAnalytics,
      ])
      ..onValue('meta.accounts', [..._accounts, _account92])
      ..onValue('meta.subcontoKinds', [
        for (final k in _kinds) {'code': k['value'], 'label': k['label']},
      ])
      ..onValue('analytics.field.list', {
        'fields': [
          for (final e in _orgTypes.entries)
            {
              'analyticType': e.key,
              'label': e.value,
              'values': {'catalog': 'analytic_object'},
              'accounts': [
                {'mask': '92', 'presence': 'ALLOWED'},
              ],
            },
        ],
        'blocks': <Object?>[],
      })
      ..onValue('report.run', {
        'title': 'Оборотно-сальдова відомість по рахунку 92',
        'columns': <Object?>[],
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/reports/trial_balance?account=92',
    );
    final report = app.harness(ReportViewerHarness.kind);
    expect(report.field('detail3'), isShown);

    final detail1 = report.field('detail1');
    await detail1.openPicker();
    expect(detail1.dropdown.shownOptions, contains('Підрозділи'));
    expect(detail1.dropdown.shownOptions, contains('Проєкт'));
    expect(detail1.dropdown.shownOptions, isNot(contains('Контрагенти')));
    await detail1.choose('Проєкт');

    await report.run();
    final params = asJsonMap(rpc.lastParams('report.run')['params']);
    expect(params['detail1'], 'user.t1');
  });
}
