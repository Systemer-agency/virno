import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/format/period.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/ui/async_view/async_view.dart';
import '../../core/ui/dense_table/dense_table.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/fields/field_editor/field_editor.dart';
import '../catalogs/catalog_extensions.dart' show fixedAssetCatalog;
import '../catalogs/catalog_item_page/object_entries_panel.dart';
import 'assets_api.dart';

/// Business date of the server, falling back to the device clock.
String _today(WidgetRef ref) =>
    ref.watch(systemInfoProvider).value?.today ?? Fmt.iso(DateTime.now());

/// Panels under a fixed asset card: «Стан на дату» (`assets.card.get`: cost,
/// depreciation, book value, accounting and tax data), «Графік амортизації»
/// (`assets.depreciationSchedule.get`) and «Проводки», which lists the entries
/// of the asset on every account up to «На дату» (надходження, введення,
/// амортизація, [ObjectEntriesPanel]).
///
/// «На дату» is at the right end of the tabs. On a phone, where the tabs take
/// the full width, it is under them, in the content of each tab. In «Проводки»
/// it ends the single row of the period, beside «З» and the panel's «⋮»,
/// because a separate row above the tabs and the head of «Проводки» would leave
/// no row of the table in view.
class AssetPanels extends ConsumerStatefulWidget {
  const AssetPanels({super.key, required this.assetId});

  final String assetId;

  @override
  ConsumerState<AssetPanels> createState() => _AssetPanelsState();
}

class _AssetPanelsState extends ConsumerState<AssetPanels> {
  String? _date;

  @override
  Widget build(BuildContext context) {
    final date = _date ?? _today(ref);
    final scheme = Theme.of(context).colorScheme;
    final dateEditor = FieldEditor(
      key: const ValueKey('asset-date'),
      meta: const FieldMeta(
        name: 'date',
        label: 'На дату',
        kind: FieldKind.date,
      ),
      value: date,
      onChanged: (v, _, {required commit}) {
        if (v != null && commit) {
          setState(() => _date = v.toString());
        }
      },
    );
    final dateField = SizedBox(
      width: 170,
      child: Padding(
        padding: const EdgeInsetsDirectional.only(end: DsSpace.lg),
        child: dateEditor,
      ),
    );
    // A phone: «На дату» over the content of a tab.
    Widget dated(Widget content) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsetsDirectional.only(
            start: DsSpace.lg,
            top: DsSpace.md,
          ),
          child: Align(
            alignment: AlignmentDirectional.centerStart,
            child: dateField,
          ),
        ),
        Expanded(child: content),
      ],
    );
    return DecoratedBox(
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: scheme.outlineVariant)),
      ),
      child: LayoutBuilder(
        builder: (context, box) {
          // On a phone, the date beside the tabs would leave room for only one
          // label, so it goes under them, in the content of each tab.
          final phone = DsBreakpoint.isPhone(box.maxWidth);
          final card = _CardView(assetId: widget.assetId, date: date);
          final schedule = _ScheduleView(assetId: widget.assetId, date: date);
          final entries = objectEntriesShown(
            ref.watch(catalogTypeProvider(fixedAssetCatalog)).value,
            ref.watch(reportsMetaProvider).value,
            runnable: menuReportsRunnable(ref),
          );
          return SectionTabs(
            tabs: [
              const AppTab('Стан на дату', key: Key('asset-tab-card')),
              const AppTab(
                'Графік амортизації',
                key: Key('asset-tab-schedule'),
              ),
              if (entries)
                const AppTab('Проводки', key: Key('asset-tab-entries')),
            ],
            trailing: [if (!phone) dateField],
            children: [
              if (phone) dated(card) else card,
              if (phone) dated(schedule) else schedule,
              if (entries)
                ObjectEntriesPanel(
                  key: ValueKey('entries:${widget.assetId}'),
                  type: fixedAssetCatalog,
                  item: widget.assetId,
                  to: date,
                  toField: phone ? dateEditor : null,
                ),
            ],
          );
        },
      ),
    );
  }
}

class _CardView extends ConsumerWidget {
  const _CardView({required this.assetId, required this.date});

  final String assetId;
  final String date;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = (asset: assetId, date: date);
    return AsyncView<AssetCard>(
      value: ref.watch(assetCardProvider(key)),
      onRetry: () => ref.invalidate(assetCardProvider(key)),
      data: (c) => SingleChildScrollView(
        padding: DsPage.body,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            KeyValueList(
              layout: KeyValueLayout.wrap,
              items: [
                KeyValue('Стан', c.statusLabel, key: const Key('asset-status')),
                if (c.inventoryNumber.isNotEmpty)
                  KeyValue('Інвентарний №', c.inventoryNumber),
                KeyValue('Введено в експлуатацію', Fmt.date(c.commissionedOn)),
                if (c.disposedOn != null)
                  KeyValue('Вибуття', Fmt.date(c.disposedOn)),
                KeyValue('Місяців експлуатації', '${c.monthsUsed}'),
                KeyValue(
                  'Рахунки',
                  [
                    c.account,
                    c.depreciationAccount,
                    c.expenseAccount,
                  ].where((a) => a.isNotEmpty).join(' / '),
                ),
              ],
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 32,
              runSpacing: 12,
              children: [
                _balances(context, 'Бухгалтерський облік', c.accounting, 'acc'),
                _balances(
                  context,
                  c.taxGroup.isEmpty
                      ? 'Податковий облік'
                      : 'Податковий облік · ${c.taxGroup}',
                  c.tax,
                  'tax',
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  Widget _balances(
    BuildContext context,
    String title,
    AssetBalances b,
    String keyPrefix,
  ) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(title, style: SectionTitle.styleOf(context, minor: true)),
      const SizedBox(height: 4),
      KeyValueList(
        layout: KeyValueLayout.wrap,
        items: [
          KeyValue(
            'Первісна вартість',
            Fmt.amount(b.cost),
            key: Key('$keyPrefix-cost'),
          ),
          KeyValue(
            'Знос',
            Fmt.amount(b.accumulated),
            key: Key('$keyPrefix-accumulated'),
          ),
          KeyValue(
            'Залишкова вартість',
            Fmt.amount(b.bookValue),
            key: Key('$keyPrefix-book'),
          ),
          if (b.method.isNotEmpty) KeyValue('Метод', b.method),
          if (b.usefulLife case final m?) KeyValue('Строк, міс.', '$m'),
          if (b.residualValue case final v?)
            KeyValue('Ліквідаційна вартість', Fmt.amount(v)),
          if (b.heldBookValue case final v?)
            KeyValue(
              'Залишкова вартість на день переведення до утримуваних для продажу',
              Fmt.amount(v),
              key: Key('$keyPrefix-held-book'),
            ),
        ],
      ),
    ],
  );
}

class _ScheduleView extends ConsumerWidget {
  const _ScheduleView({required this.assetId, required this.date});

  final String assetId;

  /// Rows up to this month are already accrued (shown dimmed).
  final String date;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final scheme = Theme.of(context).colorScheme;
    final current = date.length >= 7 ? date.substring(0, 7) : date;
    return AsyncView<AssetSchedule>(
      value: ref.watch(assetScheduleProvider(assetId)),
      onRetry: () => ref.invalidate(assetScheduleProvider(assetId)),
      data: (s) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (s.planned || (s.note?.isNotEmpty ?? false))
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 6, 12, 0),
              child: Text(
                [
                  if (s.planned) 'Актив ще не введено в експлуатацію: показано плановий графік.',
                  ?s.note,
                ].join(' '),
                style: TextStyle(color: scheme.onSurfaceVariant),
              ),
            ),
          Expanded(
            child: DenseTable<ScheduleRow>(
              semanticsId: 'assets.schedule',
              rows: s.rows,
              emptyText: 'Амортизація не нараховується',
              rowTextStyle: (context, r) => r.period.compareTo(current) <= 0
                  ? TextStyle(color: scheme.onSurfaceVariant)
                  : null,
              columns: [
                GridColumn(
                  id: 'period',
                  role: ColumnRole.date,
                  label: 'Місяць',
                  value: (r) => Period.tryParse(r.period)?.label ?? r.period,
                ),
                GridColumn(
                  id: 'accounting',
                  role: ColumnRole.amount,
                  label: 'Амортизація (БО)',
                  value: (r) => Fmt.amount(r.accounting),
                  // Shows the month's depreciation on the right of the row
                  // card, not «Залишкова (ПО)», the last number of the row.
                  card: RowCardPlace.amount,
                ),
                GridColumn(
                  id: 'accountingAccumulated',
                  role: ColumnRole.amount,
                  label: 'Знос (БО)',
                  value: (r) => Fmt.amount(r.accountingAccumulated),
                ),
                GridColumn(
                  id: 'bookValue',
                  role: ColumnRole.amount,
                  label: 'Залишкова (БО)',
                  value: (r) => Fmt.amount(r.bookValue),
                ),
                GridColumn(
                  id: 'tax',
                  role: ColumnRole.amount,
                  label: 'Амортизація (ПО)',
                  value: (r) => Fmt.amount(r.tax),
                ),
                GridColumn(
                  id: 'taxAccumulated',
                  role: ColumnRole.amount,
                  label: 'Знос (ПО)',
                  value: (r) => Fmt.amount(r.taxAccumulated),
                ),
                GridColumn(
                  id: 'taxBookValue',
                  role: ColumnRole.amount,
                  label: 'Залишкова (ПО)',
                  value: (r) => Fmt.amount(r.taxBookValue),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
