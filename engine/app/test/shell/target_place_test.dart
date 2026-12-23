// Where a target opens (the client's table of kinds): the same addresses that
// the menu, Ctrl+K and the links of the forms open (`AppRoutes`), never
// separate ones.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/core/models/target.dart';
import 'package:oblik/shell/routes.dart';
import 'package:oblik/shell/target_place.dart';

const _id = '0192f000-0000-7000-8000-00000000abcd';

SectionInfo _section(String code, List<Map<String, Object?>> items) =>
    SectionInfo(
      code: code,
      label: code,
      order: 1,
      groups: [
        SectionGroup.fromJson({
          'code': 'processors',
          'label': 'Обробки',
          'items': items,
        }),
      ],
    );

final _sections = [
  _section('vat', [
    // A screen of a module the client has.
    {
      'kind': 'PROCESSOR',
      'code': 'vat.registry',
      'label': 'Реєстр ПН',
      'route': '/vat?tab=registry',
      'onMonth': true,
    },
    // A screen of a newer client opens as the form of its method.
    {
      'kind': 'PROCESSOR',
      'code': 'vat.newer',
      'label': 'Нова обробка',
      'route': '/hologram',
      'method': 'vat.newer.run',
    },
    // A module page (processorScreen).
    {
      'kind': 'PROCESSOR',
      'code': 'inventory.costing.check',
      'label': 'Перевірити собівартість',
      'method': 'inventory.costing.check',
    },
    {
      'kind': 'PROCESSOR',
      'code': 'assets.depreciation.preview',
      'label': 'Попередній перегляд амортизації',
      'method': 'assets.depreciation.preview',
      'onMonth': true,
    },
    // Nothing to open it with.
    {'kind': 'PROCESSOR', 'code': 'vat.nothing', 'label': 'Порожня'},
  ]),
];

TargetPlace _place(Target t) => targetPlace(
  t,
  sections: _sections,
  screens: const {'vat', 'closing'},
  moduleScreen: (code, period) => switch (code) {
    'inventory.costing.check' => '/inventory/costing-check',
    'assets.depreciation.preview' =>
      '/assets/depreciation${period == null ? '' : '?period=$period'}',
    _ => null,
  },
);

String _at(Target t) => switch (_place(t)) {
  TargetRoute(:final location) => location,
  final other => fail('$t → $other'),
};

void main() {
  test('every kind goes to the address of its screen', () {
    expect(_at(const DashboardTarget()), '/');
    expect(_at(const DocumentJournalTarget()), '/documents');
    expect(
      _at(const DocumentJournalTarget(type: 'trade.sales_invoice')),
      AppRoutes.documentJournal(type: 'trade.sales_invoice'),
    );
    // The «Непроведені документи» counter of a section: the one-off filter of
    // the journal is in its address.
    expect(
      _at(
        const DocumentJournalTarget(
          type: 'manual_operation',
          status: 'DRAFT',
          from: '2026-12-01',
          to: '2026-12-31',
        ),
      ),
      '/documents?type=manual_operation&status=draft'
      '&from=2026-12-01&to=2026-12-31',
    );
    expect(
      _at(const DocumentJournalTarget(section: 'main', status: 'POSTED')),
      '/documents?section=main&status=posted',
    );
    // «Непроведені документи» of a section: only the types that are posted,
    // without documents marked for deletion, that is, the documents counted.
    expect(
      _at(
        const DocumentJournalTarget(
          section: 'main',
          status: 'DRAFT',
          from: '2026-12-01',
          to: '2026-12-31',
          postable: true,
          includeDeleted: false,
        ),
      ),
      '/documents?section=main&status=draft&from=2026-12-01&to=2026-12-31'
      '&postable=true&includeDeleted=false',
    );
    expect(_at(const DocumentTarget(_id)), '/documents/$_id');
    expect(
      _at(const NewDocumentTarget('cash.bank_receipt', basedOn: _id)),
      '/documents/new/cash.bank_receipt?basedOn=$_id',
    );
    expect(_at(const CatalogTarget('counterparty')), '/catalogs/counterparty');
    expect(
      _at(const CatalogItemTarget('counterparty', _id)),
      '/catalogs/counterparty/$_id',
    );
    expect(
      _at(const NewCatalogItemTarget('product', parent: _id, group: true)),
      '/catalogs/product/new?parent=$_id&group=1',
    );
    expect(
      _at(
        const ReportTarget(
          'trial_balance',
          params: {'from': '2026-10-01', 'to': '2026-10-31'},
          run: true,
        ),
      ),
      '/reports/trial_balance?from=2026-10-01&to=2026-10-31&run=1',
    );
    expect(_at(const SectionTarget('cash')), '/section/cash');
    expect(_at(const SectionTarget('main')), '/');
    expect(
      _at(
        const RegformTarget(
          'J0200126',
          period: '2026-10',
          state: 'NEW',
          document: _id,
        ),
      ),
      '/regforms?form=J0200126&period=2026-10&docId=$_id&state=NEW',
    );
    expect(
      _at(const ClosingTarget(period: '2026-10')),
      '/closing?period=2026-10',
    );
    expect(_at(const ClosingTarget(year: 2026)), '/closing?year=2026');
    expect(_at(const ClosingTarget()), '/closing');
    expect(_at(const ChartOfAccountsTarget()), '/accounts');
    expect(
      _at(const SettingsTarget('NORMS', norm: 'pdfo_rate', date: '2026-01-01')),
      AppRoutes.norm('pdfo_rate', date: '2026-01-01'),
    );
    expect(
      _at(const SettingsTarget('ACCOUNTING', option: 'payroll.retroDepth')),
      AppRoutes.accountingPolicyOption('payroll.retroDepth'),
    );
    expect(
      _at(const SettingsTarget('RATES', currency: 'USD')),
      AppRoutes.exchangeRatesOf('USD'),
    );
    expect(
      _at(const SettingsTarget('PROGRAM', setting: 'cash.window')),
      AppRoutes.programSettingOf('cash.window'),
    );
    expect(
      _at(const SettingsTarget('BUG_REPORTS')),
      AppRoutes.bugReportSettings,
    );
    expect(_at(const SettingsTarget('NETWORK')), AppRoutes.networkSettings);
    expect(
      _at(const HelpPageTarget('sales', anchor: 'doc-trade.sales_invoice')),
      AppRoutes.help('sales', anchor: 'doc-trade.sales_invoice'),
    );
    expect(
      _at(const AuditJournalTarget(entity: 'DOCUMENT', entityId: _id)),
      AppRoutes.auditJournal(entity: 'DOCUMENT', entityId: _id),
    );
  });

  test('a processor opens as the section page runs it: its screen, else the '
      'page of its module, else the form of its method', () {
    expect(_at(const ProcessorTarget('vat.registry')), '/vat?tab=registry');
    expect(
      _at(const ProcessorTarget('vat.newer')),
      AppRoutes.processor('vat', 'vat.newer'),
    );
    // A module page opens with no dialog over the section page.
    expect(
      _at(const ProcessorTarget('inventory.costing.check')),
      '/inventory/costing-check',
    );
  });

  test('a processor of the working period (onMonth) opens its screen on a '
      'month, keeping the query of its route', () {
    expect(
      _at(const ProcessorTarget('vat.registry', period: '2026-01')),
      '/vat?tab=registry&period=2026-01',
    );
    // The module page gets the month too.
    expect(
      _at(
        const ProcessorTarget('assets.depreciation.preview', period: '2026-01'),
      ),
      '/assets/depreciation?period=2026-01',
    );
    expect(
      Target.parse(const {
        'kind': 'PROCESSOR',
        'code': 'payroll.calculate',
        'period': '2026-01',
      }),
      const ProcessorTarget('payroll.calculate', period: '2026-01'),
    );
  });

  test('a month of a processor whose screen does not show the working '
      'period opens nothing: no month the screen would not show', () {
    for (final code in ['inventory.costing.check', 'vat.newer']) {
      expect(
        _place(ProcessorTarget(code, period: '2026-01')),
        isA<TargetNowhere>().having(
          (t) => t.reason,
          'reason',
          contains('не відкривається на місяці'),
        ),
        reason: code,
      );
    }
    // Without a month, it opens its screen.
    expect(
      _at(const ProcessorTarget('inventory.costing.check')),
      '/inventory/costing-check',
    );
  });

  test('a target without a screen in this client says why', () {
    String reason(Target t) => switch (_place(t)) {
      TargetNowhere(:final reason) => reason,
      final other => fail('$t → $other'),
    };
    expect(
      reason(const ProcessorTarget('vat.nothing')),
      'Обробка «Порожня» недоступна в цій версії програми',
    );
    expect(
      reason(const ProcessorTarget('vat.gone')),
      'Обробки «vat.gone» немає в меню',
    );
    expect(reason(const SettingsTarget('HOLOGRAM')), contains('вкладки'));
  });
}
