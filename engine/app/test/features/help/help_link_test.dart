import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/help/help_link.dart';
import 'package:oblik/features/help/help_models.dart';

/// `system.info.get.modules` of the build: the group of «Звіти» each module
/// declares.
const _modules = [
  ModuleInfo(
    code: 'engine',
    label: 'Ядро',
    reportGroup: 'Бухгалтерський облік',
  ),
  ModuleInfo(
    code: 'trade',
    label: 'Продаж і закупівля',
    reportGroup: 'Торгівля',
  ),
  ModuleInfo(
    code: 'statements',
    label: 'Фінансова звітність',
    reportGroup: 'Закриття і фінзвітність',
  ),
  ModuleInfo(
    code: 'closing',
    label: 'Закриття періоду',
    reportGroup: 'Закриття і фінзвітність',
  ),
  ModuleInfo(
    code: 'report_builder',
    label: 'Конструктор звітів',
    reportGroup: 'Бухгалтерський облік',
  ),
];

HelpPageMeta _page(
  String id, {
  String? section,
  List<String> modules = const [],
  List<(String, String)> headings = const [],
}) => HelpPageMeta(
  id: id,
  title: id,
  section: section,
  modules: modules,
  headings: [
    for (final (text, anchor) in headings)
      HelpHeading(level: 3, text: text, anchor: anchor),
  ],
);

final _index = [
  _page(
    'main',
    section: 'main',
    modules: const ['engine'],
    headings: const [('Звіти', 'звіти')],
  ),
  _page(
    'sales',
    section: 'sales',
    modules: const ['trade', 'inventory', 'vat'],
    headings: const [
      ('Реалізація товарів і послуг', 'doc-trade.sales_invoice'),
      ('Звіти', 'звіти'),
    ],
  ),
  _page(
    'inventory',
    section: 'inventory',
    modules: const ['inventory', 'trade'],
    headings: const [('Звіти', 'звіти')],
  ),
  _page(
    'retail',
    section: 'retail',
    modules: const ['retail'],
    headings: const [
      ('Звіт про роздрібні продажі (Z-звіт)', 'doc-retail.sales_report'),
      ('Журнал Z-звітів', 'журнал-z-звітів'),
      ('Звіти', 'звіти'),
      ('Довідники', 'довідники'),
      ('Імпорт Z-звітів', 'імпорт-z-звітів'),
    ],
  ),
  _page(
    'fop',
    modules: const ['fop'],
    headings: const [('Податковий статус', 'doc-fop.tax_status')],
  ),
  _page(
    'print-forms',
    modules: const ['print', 'engine', 'trade', 'retail', 'fop', 'vat'],
  ),
];

void main() {
  test('a document opens the page that has its anchor, even outside the '
      'section it is placed in (ФОП documents live in «Головне»)', () {
    expect(
      resolveHelpTarget(
        _index,
        const DocumentHelpTopic('fop.tax_status'),
        section: 'main',
      ),
      (page: 'fop', anchor: 'doc-fop.tax_status'),
    );
    expect(
      resolveHelpTarget(_index, const DocumentHelpTopic('trade.sales_invoice')),
      (page: 'sales', anchor: 'doc-trade.sales_invoice'),
    );
  });

  test('a document without an anchor falls back to the page of its '
      'module', () {
    expect(
      resolveHelpTarget(
        _index,
        const DocumentHelpTopic('retail_new', module: 'retail'),
      ),
      (page: 'retail', anchor: null),
    );
    expect(
      resolveHelpTarget(_index, const DocumentHelpTopic('unknown')),
      isNull,
    );
  });

  test('a report opens its heading on the module page, otherwise «Звіти»; '
      'core reports are left to the section', () {
    expect(
      resolveHelpTarget(
        _index,
        const ReportHelpTopic(
          'retail.z_journal',
          module: 'retail',
          label: 'Журнал Z-звітів',
        ),
      ),
      (page: 'retail', anchor: 'журнал-z-звітів'),
    );
    expect(
      resolveHelpTarget(
        _index,
        const ReportHelpTopic(
          'retail.goods_report',
          module: 'retail',
          label: 'Товарний звіт',
        ),
      ),
      (page: 'retail', anchor: 'звіти'),
    );
    // `trade` is the home module of «Продаж»; in «Склад» the inventory
    // page that lists it wins.
    expect(
      resolveHelpTarget(
        _index,
        const ReportHelpTopic('inventory.stock_balance', module: 'trade'),
        section: 'sales',
      ),
      (page: 'sales', anchor: 'звіти'),
    );
    expect(
      resolveHelpTarget(
        _index,
        const ReportHelpTopic('trial_balance', module: 'engine'),
      ),
      isNull,
    );
  });

  test('a report of the report builder is left to the section, as a core '
      'report (its module shares the group of the engine, wave G7)', () {
    final index = [
      ..._index,
      _page(
        'report-builder',
        section: 'reporting',
        modules: const ['engine', 'print'],
        headings: const [('Конструктор звітів', 'конструктор-звітів')],
      ),
    ];
    for (final module in ['engine', 'report_builder']) {
      expect(
        resolveHelpTarget(
          index,
          ReportHelpTopic(
            'report_builder.custom_report',
            module: module,
            label: 'Конструктор звітів',
          ),
          section: 'reporting',
          modules: _modules,
        ),
        isNull,
        reason: module,
      );
    }
  });

  test('a report of the financial statements opens the pages of the '
      'closing that describe it (module `statements`)', () {
    final index = [
      ..._index,
      _page(
        'profit-tax',
        section: 'reporting',
        modules: const ['closing', 'assets', 'regforms'],
        headings: const [('Звіти', 'звіти')],
      ),
      _page(
        'closing',
        section: 'closing',
        modules: const ['closing'],
        headings: const [('Звіти', 'звіти')],
      ),
      _page(
        'statements',
        section: 'reporting',
        modules: const ['closing'],
        headings: const [('Баланс', 'баланс'), ('Звіти', 'звіти')],
      ),
    ];
    // A report of `closing` with the same label opens the same page.
    for (final module in ['closing', 'statements']) {
      expect(
        resolveHelpTarget(
          index,
          ReportHelpTopic(
            'statements.balance_sheet',
            module: module,
            label: 'Баланс',
          ),
          section: 'reporting',
          modules: _modules,
        ),
        (page: 'statements', anchor: 'баланс'),
        reason: module,
      );
      expect(
        resolveHelpTarget(
          index,
          ReportHelpTopic('statements.cash_flow_statement', module: module),
          section: 'closing',
          modules: _modules,
        ),
        (page: 'closing', anchor: 'звіти'),
        reason: module,
      );
    }
  });

  test('the help area of a module without a page of its own is the module '
      'of its group of «Звіти» that has one', () {
    final index = [
      _page('closing', modules: const ['closing']),
      _page('main', modules: const ['engine']),
      _page('statistics', modules: const ['payroll', 'trade', 'statements']),
    ];
    expect(helpAreaOf('statements', index, _modules), 'closing');
    expect(helpAreaOf('report_builder', index, _modules), 'engine');
    // A module with its own page, or a call without the list of modules, keeps
    // the module as the area.
    expect(helpAreaOf('closing', index, _modules), 'closing');
    expect(helpAreaOf('statements', index, const []), 'statements');
    expect(helpAreaOf('custom', index, _modules), 'custom');
    // The appendix of a page that lists the statements does not take the
    // reports of the closing, while the page of the closing does take those of
    // the statements.
    final statistics = index[2];
    expect(helpPageCovers(statistics, 'closing', 'closing'), isFalse);
    expect(helpPageCovers(index[0], 'statements', 'closing'), isTrue);
    expect(helpPageCovers(_page('about'), 'closing', 'closing'), isTrue);
  });

  test('a catalog opens «Довідники» of its module page', () {
    expect(
      resolveHelpTarget(
        _index,
        const CatalogHelpTopic(
          'retail.store',
          module: 'retail',
          label: 'Магазини',
        ),
      ),
      (page: 'retail', anchor: 'довідники'),
    );
  });

  test('a fixed page keeps only an anchor it has', () {
    expect(
      resolveHelpTarget(
        _index,
        const PageHelpTopic('retail', anchor: 'імпорт-z-звітів'),
      ),
      (page: 'retail', anchor: 'імпорт-z-звітів'),
    );
    expect(
      resolveHelpTarget(_index, const PageHelpTopic('retail', anchor: 'немає')),
      (page: 'retail', anchor: null),
    );
    expect(resolveHelpTarget(_index, const PageHelpTopic('none')), isNull);
  });

  test('without the contents the viewer resolves the anchor itself', () {
    expect(
      helpLocationFor(
        null,
        const DocumentHelpTopic('fop.tax_status'),
        section: 'main',
      ),
      '/help?anchor=doc-fop.tax_status&section=main',
    );
    expect(
      helpLocationFor(_index, const DocumentHelpTopic('fop.tax_status')),
      '/help/fop?anchor=doc-fop.tax_status',
    );
    expect(
      helpLocationFor(_index, const ReportHelpTopic('trial_balance')),
      '/help',
    );
  });
}
