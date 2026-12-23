import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/actions/push_page.dart';
import '../../../core/ui/catalog_columns.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../analytics_api.dart';
import '../analytics_rule_dialog/analytics_rule_dialog.dart';

/// The tabs of the page.
enum AnalyticsTab {
  types('Види аналітики'),
  rules('Правила організації');

  const AnalyticsTab(this.label);

  final String label;

  /// The tab named by `?tab=` (the name of the value), otherwise the first one.
  static AnalyticsTab parse(String? name) =>
      values.where((t) => t.name == name).firstOrNull ?? types;
}

/// «Довідники → Аналітика» (the processor `catalogs.analytics`): the only menu
/// item of the analytics R.
///
/// «Види аналітики» lists the types of the database (of the core, the modules
/// and the user): Ins creates a type of the user, Enter / F2 / a double click
/// open the list of its values (so a type of the user has its list without its
/// own menu item), and «Картка виду» opens its card.
///
/// «Правила організації» lists the rules of the organization in force on «На
/// дату»: every type with the date its rule acts from and the accounts it is
/// obligatory, allowed or forbidden on. Enter / F2 is «Змінити з дати» and Del
/// is «Вимкнути з дати»: each makes a new edition of the rules from a date.
class AnalyticsPage extends StatelessWidget {
  const AnalyticsPage({super.key, this.tab});

  /// The address of the page.
  static const route = '/catalogs/analytics';

  /// The tab of `?tab=`.
  final String? tab;

  @override
  Widget build(BuildContext context) => PageFrame(
    title: 'Аналітика',
    child: SectionTabs(
      initialIndex: AnalyticsTab.parse(tab).index,
      tabs: [
        for (final t in AnalyticsTab.values)
          AppTab(t.label, key: Key('analytics-tab-${t.name}')),
      ],
      children: const [AnalyticTypesView(), AnalyticsRulesView()],
    ),
  );
}

/// The tab «Види аналітики».
class AnalyticTypesView extends ConsumerStatefulWidget {
  const AnalyticTypesView({super.key});

  @override
  ConsumerState<AnalyticTypesView> createState() => _AnalyticTypesViewState();
}

class _AnalyticTypesViewState extends ConsumerState<AnalyticTypesView> {
  final _table = GlobalKey<DenseTableState<CatalogItem>>();
  final _focus = FocusNode(debugLabel: 'analytics-types-table');

  /// The keyboard goes into the table once its rows are there: the tab is also
  /// reopened by Alt/Ctrl+PgUp, and Ins, Enter and F2 must then act
  /// immediately, rather than on the button the tab bar left focused.
  bool _focusTable = true;

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  /// «Створити вид»: opens the card of a new type. When the user returns, the
  /// type saved there is the selected row, shown with the «just changed» mark,
  /// like a new item in a catalog list.
  Future<void> _create() async {
    final before = {
      for (final t in ref.read(analyticTypesProvider).value ?? <CatalogItem>[])
        t.id,
    };
    await pushPage(context, AppRoutes.newCatalogItem(analyticTypeCatalog));
    if (!mounted) return;
    ref.invalidate(analyticTypesProvider);
    final rows = await ref.read(analyticTypesProvider.future);
    final i = rows.indexWhere((t) => !before.contains(t.id));
    if (i < 0 || !mounted) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _table.currentState?.reveal(i);
      // Back from the card: the keyboard is on the new row, the next Ins is not
      // lost.
      if (_focus.context != null) _focus.requestFocus();
    });
  }

  @override
  Widget build(BuildContext context) {
    final meta = ref.watch(catalogTypeProvider(analyticTypeCatalog)).value;
    final value = ref.watch(analyticTypesProvider);
    if (_focusTable && value is AsyncData) {
      _focusTable = false;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _focus.context != null) _focus.requestFocus();
      });
    }
    return Padding(
      padding: const EdgeInsets.only(top: DsSpace.md),
      child: ListBuilder<CatalogItem>(
        id: 'analytics.types',
        tableKey: _table,
        focusNode: _focus,
        value: value,
        onRetry: () => ref.invalidate(analyticTypesProvider),
        rowKey: (t) => t.id,
        emptyText: 'Видів аналітики ще немає',
        columns: catalogColumns(meta),
        actions: (t) => [
          AppAction(
            id: 'create',
            label: 'Створити вид',
            icon: Icons.add,
            primary: true,
            shortcut: AppCommands.create,
            hint:
                'Свій вид аналітики: назва, звідки значення, чи може бути '
                'об\'єктом витрат',
            run: () async {
              await _create();
              return null;
            },
          ),
          AppAction(
            id: 'open',
            label: 'Значення',
            icon: Icons.list_alt_outlined,
            shortcut: AppCommands.open,
            enabled: t != null,
            disabledReason: t == null ? 'Немає вибраного виду' : null,
            hint: 'Список значень виду: власні об\'єкти чи елементи довідника',
            run: () async {
              await pushPage(context, analyticValuesLocation(t!.code));
              return null;
            },
          ),
          AppAction(
            id: 'card',
            label: 'Картка виду',
            icon: Icons.edit_outlined,
            enabled: t != null,
            disabledReason: t == null ? 'Немає вибраного виду' : null,
            run: () async {
              await pushPage(
                context,
                AppRoutes.catalogItem(analyticTypeCatalog, t!.id!),
              );
              return null;
            },
          ),
        ],
      ),
    );
  }
}

/// The address of the value list of the type [code], the same one a module's
/// shortcut opens (`/catalogs/analytics/<code>`).
String analyticValuesLocation(String code) =>
    '${AnalyticsPage.route}/${Uri.encodeComponent(code)}';

/// The tab «Правила організації».
class AnalyticsRulesView extends ConsumerStatefulWidget {
  const AnalyticsRulesView({super.key});

  @override
  ConsumerState<AnalyticsRulesView> createState() => _AnalyticsRulesViewState();
}

/// A row of the rules: a type of the database with its rule on the date.
typedef AnalyticsRuleRow = ({CatalogItem type, AnalyticsRule? rule});

class _AnalyticsRulesViewState extends ConsumerState<AnalyticsRulesView> {
  /// The «На дату» the user typed; `null` means the business date.
  String? _date;

  /// The table of the rules. The keyboard goes there, not to the first button,
  /// when the tab is shown and its rows have arrived, so ↑ ↓ and F2 work
  /// immediately after Ctrl+PgDn, as on the «Види аналітики» tab.
  final _table = FocusNode(debugLabel: 'analytics-rules-table');
  bool _focusTable = true;

  @override
  void dispose() {
    _table.dispose();
    super.dispose();
  }

  Future<String?> _edit(
    String org,
    AnalyticsRules rules,
    AnalyticsRuleRow row,
    bool switchOff,
  ) async {
    final today = ref.read(businessTodayProvider);
    final saved = await showAnalyticsRuleDialog(
      context,
      org: org,
      today: today,
      type: row.type,
      rules: rules,
      switchOff: switchOff,
    );
    if (saved == null || !mounted) return null;
    ref.invalidate(analyticsRulesProvider);
    return analyticsRuleSavedText(row.type, saved.date, !switchOff);
  }

  List<AppAction> _actions(
    String? org,
    AnalyticsRules? rules,
    AnalyticsRuleRow? row,
  ) {
    final ready = org != null && rules != null && row != null;
    final reason = org == null
        ? 'Немає вибраної організації'
        : row == null
        ? 'Немає вибраного виду'
        : null;
    final on = row?.rule?.enabled ?? false;
    return [
      AppAction(
        id: 'open',
        label: 'Змінити з дати',
        icon: Icons.edit_calendar_outlined,
        primary: true,
        shortcut: AppCommands.open,
        enabled: ready,
        disabledReason: reason,
        hint: 'Рахунки, обов\'язковість і типове значення виду з дати',
        run: () => _edit(org!, rules!, row!, false),
      ),
      AppAction(
        id: 'markDeletion',
        label: 'Вимкнути з дати',
        icon: Icons.event_busy_outlined,
        shortcut: AppCommands.markDeletion,
        destructive: true,
        enabled: ready && on,
        disabledReason: reason ?? (on ? null : 'Вид не ввімкнено на цю дату'),
        hint: 'З дати документи не показують вид, проводки його не несуть',
        run: () => _edit(org!, rules!, row!, true),
      ),
      AppAction(
        id: 'refresh',
        label: 'Оновити',
        icon: Icons.refresh,
        shortcut: AppCommands.refresh,
        run: () async {
          ref
            ..invalidate(analyticsRulesProvider)
            ..invalidate(analyticTypesProvider);
          return null;
        },
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final org = ref.watch(activeOrgIdProvider);
    final String date = _date ?? ref.watch(businessTodayProvider);
    final rulesValue = org == null
        ? const AsyncValue<AnalyticsRules?>.data(null)
        : ref.watch(analyticsRulesProvider((org: org, date: date)));
    final typesValue = ref.watch(analyticTypesProvider);
    final rules = rulesValue.value;
    final value = switch ((typesValue, rulesValue)) {
      (AsyncError(:final error, :final stackTrace), _) ||
      (
        _,
        AsyncError(:final error, :final stackTrace),
      ) => AsyncValue<List<AnalyticsRuleRow>>.error(error, stackTrace),
      (AsyncData(value: final types), AsyncData()) =>
        AsyncValue<List<AnalyticsRuleRow>>.data([
          for (final t in types)
            if (rules?.of(t.code) case final rule?)
              (type: t, rule: rule)
            else if (!t.deletionMark)
              (type: t, rule: null),
        ]),
      _ => const AsyncValue<List<AnalyticsRuleRow>>.loading(),
    };
    if (_focusTable && value is AsyncData) {
      _focusTable = false;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _table.context != null) _table.requestFocus();
      });
    }
    String accounts(AnalyticsRuleRow r, Presence p) =>
        r.rule?.enabled ?? false ? (r.rule!.masksWith(p).join(', ')) : '';
    return Padding(
      padding: const EdgeInsets.only(top: DsSpace.md),
      child: ListBuilder<AnalyticsRuleRow>(
        id: 'analytics.rules',
        focusNode: _table,
        value: value,
        onRetry: () => ref
          ..invalidate(analyticsRulesProvider)
          ..invalidate(analyticTypesProvider),
        rowKey: (r) => r.type.id,
        actions: (r) => _actions(org, rules, r),
        emptyText: 'Видів аналітики ще немає',
        rowTextStyle: (context, r) =>
            r.rule?.enabled ?? false ? null : DsText.muted(context),
        filters: SizedBox(
          width: DsForm.track,
          child: FieldEditor(
            key: const Key('analytics-rules-date'),
            meta: const FieldMeta(
              name: 'asOf',
              label: 'На дату',
              kind: FieldKind.date,
              required: true,
              hint: 'Правила, що діють на цю дату',
            ),
            value: date,
            onChanged: (v, _, {required commit}) {
              if (commit && v is String && v.isNotEmpty && v != date) {
                setState(() => _date = v);
              }
            },
          ),
        ),
        columns: [
          GridColumn(
            id: 'type',
            label: 'Вид аналітики',
            value: (r) => r.type.display,
            flex: 3,
          ),
          GridColumn(
            id: 'enabled',
            label: 'Діє',
            value: (r) => switch (r.rule) {
              null => 'не ввімкнено',
              final AnalyticsRule rule when rule.enabled =>
                'з ${Fmt.date(rule.validFrom)}',
              final AnalyticsRule rule =>
                'вимкнено з ${Fmt.date(rule.validFrom)}',
            },
            sortValue: (r) => r.rule?.enabled ?? false ? r.rule!.validFrom : '',
            flex: 2,
          ),
          for (final p in Presence.values)
            GridColumn(
              id: p.wire,
              label: '${capitalize(p.label)} на',
              value: (r) => accounts(r, p),
              flex: 3,
            ),
          GridColumn(
            id: 'derived',
            label: 'Похідний від об\'єкта витрат',
            value: (r) => r.rule?.derivedFromCostObject ?? false ? 'так' : '',
            flex: 2,
          ),
        ],
      ),
    );
  }
}
