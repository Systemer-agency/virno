import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/models/server_enums.g.dart';
import '../../../core/providers.dart';
import '../../../core/server_permits.dart';
import '../../../core/session.dart';
import '../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/actions/push_page.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../../help/help_link.dart';
import '../../reports/period_report_view.dart';
import '../production_api.dart';

/// Tabs of «Виробництво» (`/production?tab=…`).
enum ProductionTab {
  costing('Калькуляція'),
  planned('Планова собівартість'),
  articles('Статті калькуляції'),
  divisions('Налаштування виробничих підрозділів');

  const ProductionTab(this.label);

  final String label;

  /// Heading of engine/docs/help/06-production.md that describes the tab.
  String get helpAnchor => switch (this) {
    costing => 'звіти',
    planned => 'doc-production.planned_cost_setting',
    articles || divisions => 'довідники-і-налаштування',
  };

  static ProductionTab parse(String? wire) =>
      ProductionTab.values.where((t) => t.name == wire).firstOrNull ?? costing;
}

/// «Виробництво»: the actual costing of the month (НП(С)БО 16, МР 373), the
/// planned cost from the specifications, the costing attributes of the
/// expense items and the production settings of the divisions.
class ProductionPage extends ConsumerWidget {
  const ProductionPage({super.key, this.initialTab = ProductionTab.costing});

  final ProductionTab initialTab;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final org = ref.watch(activeOrganizationProvider);
    final period = ref.watch(workingPeriodProvider);
    final helpTopic = PageHelpTopic(
      'production',
      anchor: initialTab.helpAnchor,
    );
    return HelpTopicScope(
      topic: helpTopic,
      child: AppTabController(
        length: ProductionTab.values.length,
        initialIndex: initialTab.index,
        child: PageFrame(
          // Tab and Enter move through the fields, then to the buttons
          fieldsFirst: true,
          title: 'Виробництво',
          subtitle: '${org.value?.name ?? ''} • ${period.label}',
          actions: [
            OutlinedButton(
              key: const Key('production-boms'),
              onPressed: () =>
                  context.go(AppRoutes.catalog(ProductionCodes.bom)),
              child: const Text('Специфікації'),
            ),
            OutlinedButton(
              key: const Key('production-outputs'),
              onPressed: () => context.go(
                AppRoutes.documentJournal(type: 'production.output'),
              ),
              child: const Text('Звіти виробництва'),
            ),
            HelpTopicButton(topic: helpTopic, section: 'production'),
          ],
          child: AsyncView(
            value: org,
            onRetry: () => ref.invalidate(organizationsProvider),
            data: (o) => o?.id == null
                ? const EmptyState(
                    icon: DsIcons.companyOff,
                    message: 'Немає організацій. Створіть організацію.',
                  )
                : Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      AppTabBar.page(
                        tabs: [
                          for (final t in ProductionTab.values)
                            AppTab(
                              t.label,
                              key: Key('production-tab-${t.name}'),
                            ),
                        ],
                      ),
                      Expanded(
                        child: AppTabView(
                          children: [
                            _CostingView(org: o!.id!, period: period),
                            PlannedCostView(org: o.id!, period: period),
                            const CostArticlesView(),
                            _DivisionsView(org: o.id!, period: period),
                          ],
                        ),
                      ),
                    ],
                  ),
          ),
        ),
      ),
    );
  }
}

// --- costing -------------------------------------------------------------------

/// The costing reports of the month: the actual cost sheet, the allocation
/// of overhead and the statement of WIP (account 23).
class _CostingView extends StatefulWidget {
  const _CostingView({required this.org, required this.period});

  final String org;
  final Period period;

  @override
  State<_CostingView> createState() => _CostingViewState();
}

class _CostingViewState extends State<_CostingView> {
  String _code = ProductionCodes.costSheet;

  static const _reports = [
    (ProductionCodes.costSheet, 'Фактична собівартість'),
    (ProductionCodes.overheadSheet, 'Розподіл ЗВВ'),
    (ProductionCodes.wipStatement, 'НЗВ (рахунок 23)'),
    (ProductionCodes.outputReport, 'Випуск продукції'),
  ];

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            DsPage.gutter,
            DsPage.gutter,
            DsPage.gutter,
            0,
          ),
          child: Wrap(
            spacing: 12,
            runSpacing: 8,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              LayoutBuilder(
                builder: (context, box) {
                  final choice = AppSegmented<String>(
                    key: const Key('costing-report'),
                    segments: [
                      for (final (code, label) in _reports)
                        AppSegment(code, label),
                    ],
                    selected: _code,
                    onChanged: (c) => setState(() => _code = c),
                  );
                  // Four long names do not fit a phone: the switch
                  // scrolls instead of breaking them letter by letter.
                  return DsBreakpoint.isPhone(box.maxWidth)
                      ? SingleChildScrollView(
                          scrollDirection: Axis.horizontal,
                          child: choice,
                        )
                      : choice;
                },
              ),
              Text(
                'До закриття місяця фактична собівартість дорівнює плановій; '
                'коригування до фактичної робить крок закриття «Виробництво» '
                '(НП(С)БО 16 п. 11–16).',
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ],
          ),
        ),
        Expanded(
          child: PeriodReportView(
            key: ValueKey(_code),
            reportKey: (
              org: widget.org,
              period: widget.period,
              code: _code,
              extra: '',
            ),
          ),
        ),
      ],
    );
  }
}

// --- planned cost --------------------------------------------------------------

/// Proposal of the planned materials cost of a product from its
/// specification and the creation of «Встановлення
/// планової собівартості» with these rows.
class PlannedCostView extends ConsumerStatefulWidget {
  const PlannedCostView({super.key, required this.org, required this.period});

  final String org;
  final Period period;

  @override
  ConsumerState<PlannedCostView> createState() => _PlannedCostViewState();
}

class _PlannedCostViewState extends ConsumerState<PlannedCostView> {
  String? _product;

  String get _date => widget.period.fromIso;

  Future<String?> _createDocument(PlannedFromBom p) async {
    final api = ref.read(apiProvider);
    var doc = await api.docNew(
      ProductionCodes.plannedCostSetting,
      widget.org,
      date: _date,
    );
    for (final r in p.rows) {
      doc = doc.withRowInserted('rows', doc.rows('rows').length, {
        'product': r.item,
        'expenseItem': r.article,
        r'expenseItem$': r.articleName,
        'amount': r.amount,
      });
    }
    // The server derives what the rows imply (no-local-doc-build).
    doc = await api.docRecalc(doc);
    if (!mounted) return null;
    await pushPage(
      context,
      AppRoutes.newDocument(ProductionCodes.plannedCostSetting),
      extra: doc,
    );
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final product = _product;
    final proposal = product == null
        ? null
        : ref.watch(
            plannedFromBomProvider((
              org: widget.org,
              item: product,
              date: _date,
            )),
          );
    final p = proposal?.value;
    final products = ref.watch(bomProductsProvider(widget.org));
    // «Створити специфікацію» and «Створити «Встановлення планової
    // собівартості»» follow «Створення» of their type.
    final newBom = catalogPermit(
      ref,
      ProductionCodes.bom,
      StandardCommand.create,
    );
    final newPlanned = createDocumentPermit(
      ref,
      ProductionCodes.plannedCostSetting,
    );
    return AsyncView<List<({String id, String name})>>(
      value: products,
      onRetry: () => ref.invalidate(bomProductsProvider(widget.org)),
      data: (list) {
        if (list.isEmpty) {
          return EmptyState(
            icon: DsIcons.tree,
            message:
                'Немає специфікацій (норм витрат). Планова собівартість '
                'матеріалів пропонується за специфікацією продукту.',
            action: Tooltip(
              message: newBom.reason ?? '',
              child: FilledButton.icon(
                key: const Key('production-new-bom'),
                onPressed: newBom.isAllowed
                    ? () => context.go(
                        AppRoutes.newCatalogItem(ProductionCodes.bom),
                      )
                    : null,
                icon: const Icon(DsIcons.add),
                label: const Text('Створити специфікацію'),
              ),
            ),
          );
        }
        return ActionHost(
          actions: [
            if (p != null)
              AppAction(
                id: 'createPlanned',
                label: 'Створити «Встановлення планової собівартості»',
                icon: DsIcons.docAdd,
                primary: true,
                enabled: newPlanned.isAllowed && p.rows.isNotEmpty,
                disabledReason:
                    newPlanned.reason ?? 'Специфікація не дала жодного рядка',
                run: () => _createDocument(p),
              ),
          ],
          child: Builder(
            builder: (context) => _planned(context, list, proposal),
          ),
        );
      },
    );
  }

  Widget _planned(
    BuildContext context,
    List<({String id, String name})> list,
    AsyncValue<PlannedFromBom>? proposal,
  ) {
    final theme = Theme.of(context);
    final p = proposal?.value;
    final busy = ActionHost.of(context).busy || (proposal?.isLoading ?? false);
    return ListView(
      padding: DsPage.body,
      children: [
        Wrap(
          spacing: 12,
          runSpacing: 8,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            SizedBox(
              width: 360,
              child: DsDropdownField<String>(
                key: const Key('planned-product'),
                value: _product,
                label: 'Продукт',
                items: [
                  for (final i in list)
                    DropdownMenuItem(
                      value: i.id,
                      child: Text(i.name, overflow: TextOverflow.ellipsis),
                    ),
                ],
                onChanged: busy
                    ? null
                    : (v) {
                        if (v != null) setState(() => _product = v);
                      },
              ),
            ),
            Text(
              'Собівартість матеріалів — за останньою ціною запасів на '
              '${Fmt.date(_date)}.',
              style: theme.textTheme.bodySmall,
            ),
          ],
        ),
        const SizedBox(height: DsSpace.lg),
        BusyBar(busy: busy),
        if (proposal != null && proposal.hasError && !proposal.isLoading) ...[
          const SizedBox(height: 12),
          ErrorBanner(
            error: proposal.error!,
            onClose: () => setState(() => _product = null),
          ),
        ],
        if (p != null) ...[
          const SizedBox(height: 16),
          SectionTitle('Специфікація: ${p.bomName}'),
          const SizedBox(height: 8),
          DsCard(
            margin: EdgeInsets.zero,
            clipBehavior: Clip.antiAlias,
            child: DenseTable<PlannedProposal>(
              semanticsId: 'production.planned',
              key: const Key('planned-rows'),
              rows: p.rows,
              maxVisibleRows: 12,
              emptyText: 'Специфікація не дала жодного рядка',
              columns: [
                GridColumn(
                  id: 'articleName',
                  label: 'Стаття калькуляції',
                  value: (r) => r.articleName,
                  flex: 3,
                ),
                GridColumn(
                  id: 'amount',
                  role: ColumnRole.amount,
                  label: 'Сума на 1 одиницю',
                  value: (r) => Fmt.price(r.amount),
                ),
              ],
            ),
          ),
          const SizedBox(height: 4),
          Text(
            'Разом на одиницю: '
            '${Fmt.price(p.total)}. '
            'Інші статті (заробітна плата, ЗВВ) додайте в документі '
            'вручну.',
            style: theme.textTheme.bodySmall,
          ),
          if (p.missing.isNotEmpty) ...[
            const SizedBox(height: 8),
            Text(
              'Немає собівартості на дату для: ${p.missing.join(', ')}. '
              'Внесіть надходження або планову собівартість цих '
              'матеріалів.',
              key: const Key('planned-missing'),
              style: TextStyle(color: theme.colorScheme.error),
            ),
          ],
          const SizedBox(height: 12),
          const Align(alignment: Alignment.centerLeft, child: ActionButtons()),
        ],
      ],
    );
  }
}

// --- cost articles -------------------------------------------------------------

/// The costing attributes of the expense items: article, behaviour of
/// overhead, element of operating costs.
class CostArticlesView extends ConsumerStatefulWidget {
  const CostArticlesView({super.key});

  @override
  ConsumerState<CostArticlesView> createState() => _CostArticlesViewState();
}

class _CostArticlesViewState extends ConsumerState<CostArticlesView> {
  /// Changed rows by expense item.
  final _changes = <String, CostArticleRow>{};

  Future<String?> _save(List<CostArticleRow> original) async {
    final changed = [
      for (final r in original)
        if (_changes[r.expenseItem] case final c? when !c.sameAttrs(r)) c,
    ];
    if (changed.isEmpty) {
      setState(_changes.clear);
      return null;
    }
    await ref.read(productionApiProvider).setArticles(changed);
    if (!mounted) return null;
    _changes.clear();
    ref.invalidate(costArticlesProvider);
    return 'Статті калькуляції записано: ${changed.length}';
  }

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(costArticlesProvider);
    // `production.costArticle.set` for the caller.
    final write = methodPermit(ref, costArticleSetMethod);
    return AsyncView<List<CostArticleRow>>(
      value: value,
      onRetry: () => ref.invalidate(costArticlesProvider),
      // A page that writes typed data: Ctrl+S, and the question
      // before the changes are lost.
      data: (rows) => UnsavedGuard(
        dirty: () => _changes.isNotEmpty,
        save: write.isAllowed
            ? () async {
                await _save(rows);
                return _changes.isEmpty;
              }
            : null,
        discard: _changes.clear,
        title: 'Закрити статті калькуляції?',
        message:
            'Статті калькуляції змінено і не записано. Якщо закрити без '
            'запису, зміни буде втрачено.',
        child: ActionHost(
          actions: [
            AppAction(
              id: 'saveArticles',
              label: _changes.isEmpty
                  ? 'Записати'
                  : 'Записати зміни: ${_changes.length}',
              icon: DsIcons.save,
              primary: true,
              shortcut: AppCommands.save,
              enabled: write.isAllowed && _changes.isNotEmpty,
              disabledReason: write.reason ?? 'Статті не змінено',
              run: () => _save(rows),
            ),
          ],
          child: Focus(
            autofocus: true,
            child: Builder(builder: (context) => _table(context, rows)),
          ),
        ),
      ),
    );
  }

  Widget _table(BuildContext context, List<CostArticleRow> rows) {
    final theme = Theme.of(context);
    final busy = ActionHost.of(context).busy;
    Widget dropdown<T extends Enum>(
      CostArticleRow r,
      String field,
      List<T> values,
      String Function(T) label,
      T value,
      CostArticleRow Function(T) apply,
    ) => DsInlineDropdown<T>(
      key: Key('article-$field-${r.code}'),
      value: value,
      items: [
        for (final v in values)
          DropdownMenuItem(
            value: v,
            child: Text(label(v), overflow: TextOverflow.ellipsis),
          ),
      ],
      onChanged: busy
          ? null
          : (v) {
              if (v == null) return;
              setState(() => _changes[r.expenseItem] = apply(v));
            },
    );

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            DsPage.gutter,
            DsSpace.lg,
            DsPage.gutter,
            DsSpace.md,
          ),
          child: _NoteWithActions(
            note: Text(
              'Стаття калькуляції групує витрати в калькуляції (МР 373 '
              'п. 305); постійні ЗВВ розподіляються в межах нормальної '
              'потужності (НП(С)БО 16 п. 16); елемент витрат — для '
              'розділу III форми № 2 (НП(С)БО 16 п. 21–26). Курсивом — '
              'типові значення, ще не записані.',
              style: theme.textTheme.bodySmall,
            ),
            actions: const [ActionButtons()],
          ),
        ),
        Expanded(
          child: DsCard(
            margin: const EdgeInsets.fromLTRB(
              DsPage.gutter,
              0,
              DsPage.gutter,
              DsPage.gutter,
            ),
            clipBehavior: Clip.antiAlias,
            child: DenseTable<CostArticleRow>(
              semanticsId: 'production.articles',
              key: const Key('articles-table'),
              rows: [for (final r in rows) _changes[r.expenseItem] ?? r],
              emptyText: 'Немає статей витрат',
              rowTextStyle: (context, r) =>
                  r.typical && !_changes.containsKey(r.expenseItem)
                  ? const TextStyle(fontStyle: FontStyle.italic)
                  : null,
              columns: [
                GridColumn(
                  id: 'code',
                  role: ColumnRole.code,
                  label: 'Код',
                  value: (r) => r.code,
                ),
                GridColumn(
                  id: 'name',
                  label: 'Стаття витрат',
                  value: (r) => r.name,
                  flex: 3,
                ),
                GridColumn(
                  id: 'account',
                  role: ColumnRole.code,
                  label: 'Рахунок',
                  value: (r) => r.account,
                ),
                GridColumn(
                  id: 'costArticle',
                  label: 'Стаття калькуляції',
                  value: (r) => r.costArticle.label,
                  flex: 3,
                  builder: (context, r) => dropdown(
                    r,
                    'cost',
                    CostArticle.values,
                    (v) => v.label,
                    r.costArticle,
                    (v) => r.copyWith(costArticle: v),
                  ),
                ),
                GridColumn(
                  id: 'overheadBehavior',
                  role: ColumnRole.code,
                  label: 'ЗВВ',
                  value: (r) => r.overheadBehavior.label,
                  builder: (context, r) => dropdown(
                    r,
                    'behavior',
                    Behavior.values,
                    (v) => v.label,
                    r.overheadBehavior,
                    (v) => r.copyWith(overheadBehavior: v),
                  ),
                ),
                GridColumn(
                  id: 'element',
                  label: 'Елемент витрат',
                  value: (r) => r.element.label,
                  flex: 2,
                  builder: (context, r) => dropdown(
                    r,
                    'element',
                    CostElement.values,
                    (v) => v.label,
                    r.element,
                    (v) => r.copyWith(element: v),
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

// --- divisions -----------------------------------------------------------------

class _DivisionsView extends ConsumerWidget {
  const _DivisionsView({required this.org, required this.period});

  final String org;
  final Period period;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = (org: org, date: period.toIso);
    final value = ref.watch(divisionSettingsProvider(key));
    final setup = createDocumentPermit(ref, ProductionCodes.divisionSetup);
    final theme = Theme.of(context);
    return AsyncView<List<DivisionSettingsRow>>(
      value: value,
      onRetry: () => ref.invalidate(divisionSettingsProvider(key)),
      data: (rows) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(
              DsPage.gutter,
              DsSpace.lg,
              DsPage.gutter,
              DsSpace.md,
            ),
            child: _NoteWithActions(
              note: Text(
                'Налаштування на ${Fmt.date(period.toIso)}: рівень '
                'закриття, метод оцінки НЗВ (МР 373 п. 578), бази '
                'розподілу, нормальна потужність (НП(С)БО 16 п. 16). '
                'Змінюються документом «Налаштування виробничого підрозділу» з дати '
                'документа. '
                '${AppCommands.byInput(context, keys: 'Enter — відкрити документ, що задав значення.', touch: 'Торкніться рядка, щоб відкрити документ, що задав значення.')}',
                style: theme.textTheme.bodySmall,
              ),
              actions: [
                OutlinedButton(
                  onPressed: () =>
                      context.go(AppRoutes.catalog(ProductionCodes.division)),
                  child: const Text('Підрозділи'),
                ),
                // «Створення» of «Налаштування виробничого підрозділу»
                Tooltip(
                  message: setup.reason ?? '',
                  child: FilledButton.icon(
                    key: const Key('division-setup-new'),
                    onPressed: setup.isAllowed
                        ? () => context.push(
                            AppRoutes.newDocument(
                              ProductionCodes.divisionSetup,
                            ),
                          )
                        : null,
                    icon: const Icon(DsIcons.add),
                    label: const Text('Змінити налаштування'),
                  ),
                ),
              ],
            ),
          ),
          Expanded(
            child: DsCard(
              margin: const EdgeInsets.fromLTRB(
                DsPage.gutter,
                0,
                DsPage.gutter,
                DsPage.gutter,
              ),
              clipBehavior: Clip.antiAlias,
              child: DenseTable<DivisionSettingsRow>(
                semanticsId: 'production.divisions',
                key: const Key('divisions-table'),
                autofocus: true,
                rows: rows,
                emptyText: 'Немає підрозділів',
                onActivate: (_, r) {
                  final source = r.source;
                  if (source != null) {
                    unawaited(context.push(AppRoutes.document(source)));
                  } else if (r.division != null) {
                    unawaited(
                      context.push(
                        AppRoutes.catalogItem(
                          ProductionCodes.division,
                          r.division!,
                        ),
                      ),
                    );
                  }
                },
                columns: [
                  GridColumn(
                    id: 'name',
                    label: 'Підрозділ',
                    value: (r) =>
                        r.division == null ? '(без підрозділу)' : r.name,
                    flex: 3,
                  ),
                  GridColumn(
                    id: 'kind',
                    role: ColumnRole.code,
                    label: 'Вид',
                    value: (r) => r.kind.label,
                  ),
                  GridColumn(
                    id: 'closingLevel',
                    role: ColumnRole.amount,
                    label: 'Рівень',
                    value: (r) => '${r.closingLevel}',
                  ),
                  GridColumn(
                    id: 'wipMethod',
                    label: 'Оцінка НЗВ',
                    value: (r) => r.wipMethod.label,
                    flex: 2,
                  ),
                  GridColumn(
                    id: 'directBase',
                    label: 'База прямих',
                    value: (r) => r.directBase?.label ?? '',
                    flex: 2,
                  ),
                  GridColumn(
                    id: 'overheadBase',
                    label: 'База ЗВВ',
                    value: (r) => r.overheadBase?.label ?? '',
                    flex: 2,
                  ),
                  GridColumn(
                    id: 'capacityMeasure',
                    label: 'Нормальна потужність',
                    value: (r) => r.normalCapacity == null
                        ? '—'
                        : '${Fmt.decimal(r.normalCapacity)} '
                              '(${r.capacityMeasure?.label ?? ''})',
                    flex: 2,
                  ),
                  GridColumn(
                    id: 'outputKind',
                    role: ColumnRole.code,
                    label: 'Випуск',
                    value: (r) => r.outputKind.label,
                  ),
                  GridColumn(
                    id: 'source',
                    role: ColumnRole.code,
                    label: 'Джерело',
                    value: (r) => r.source == null ? 'типові' : 'документ',
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// An explanation with a tab's commands: the commands sit to its right, or
/// below it on a phone ([DsBreakpoint.phone]), so the text keeps its width
/// instead of breaking letter by letter.
class _NoteWithActions extends StatelessWidget {
  const _NoteWithActions({required this.note, required this.actions});

  final Widget note;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      if (DsBreakpoint.isPhone(box.maxWidth)) {
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            note,
            const SizedBox(height: DsSpace.md),
            Wrap(
              spacing: DsSpace.md,
              runSpacing: DsSpace.sm,
              children: actions,
            ),
          ],
        );
      }
      return Row(
        children: [
          Expanded(child: note),
          for (final (i, a) in actions.indexed) ...[
            SizedBox(width: i == 0 ? DsSpace.lg : DsSpace.md),
            a,
          ],
        ],
      );
    },
  );
}
