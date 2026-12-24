import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/models/models.dart';
import '../../../core/session.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../catalogs/catalog_extensions.dart';
import '../../catalogs/catalog_item_dialog/catalog_item_dialog.dart';
import '../../help/help_link.dart';
import '../assets_api.dart';

/// «Розрахунок за активами»: the month's depreciation by asset, calculated
/// without recording it (`assets.depreciation.preview`), which is what the
/// «Нарахування амортизації» step of month closing will post.
///
/// A shell page opened over the page of «ОЗ і НМА» or over «Закриття періоду»;
/// «←», Esc and Alt+← go back there. The page shows the working period and
/// follows its changes; a closing step opens it on its month (`?period=`, which
/// the shell takes as the working period).
///
/// A row opens the card of its asset (Enter, a double click), where the
/// accountant changes the useful life or the method; the calculation is
/// requested again when the card closes. Ctrl+Shift+F5 requests it again
/// immediately.
class DepreciationPreviewPage extends ConsumerWidget {
  const DepreciationPreviewPage({super.key});

  static const _help = PageHelpTopic('assets');

  /// The calculation for the month [period] of the organization [org].
  static ({String org, String period}) keyOf(String org, Period period) =>
      (org: org, period: period.toString());

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final month = ref.watch(workingPeriodProvider);
    final org = ref.watch(activeOrganizationProvider);
    final id = org.value?.id;
    final value = id == null
        ? null
        : ref.watch(depreciationPreviewProvider(keyOf(id, month)));
    return HelpTopicScope(
      topic: _help,
      child: ActionHost(
        actions: [
          AppAction(
            id: 'refresh',
            label: 'Оновити',
            icon: Icons.refresh,
            shortcut: AppCommands.refresh,
            enabled: id != null,
            run: () async {
              if (id != null) {
                ref.invalidate(depreciationPreviewProvider(keyOf(id, month)));
              }
              return null;
            },
          ),
        ],
        child: PageFrame(
          key: const Key('depreciation-preview'),
          title: 'Амортизація за ${month.label.toLowerCase()} (попередньо)',
          subtitle: org.value?.name,
          busy: value != null && value.isLoading && value.hasValue,
          actions: const [
            ActionButtons(),
            HelpTopicButton(topic: _help, section: 'assets'),
          ],
          child: AsyncView(
            value: org,
            onRetry: () => ref.invalidate(organizationsProvider),
            data: (_) => id == null || value == null
                ? const EmptyState(
                    icon: Icons.domain_disabled_outlined,
                    message: 'Немає організацій. Створіть організацію.',
                  )
                : _PreviewBody(preview: keyOf(id, month), value: value),
          ),
        ),
      ),
    );
  }
}

/// The server's notes, the assets and the totals of both ledgers.
class _PreviewBody extends ConsumerWidget {
  const _PreviewBody({required this.preview, required this.value});

  /// The organization and the month of the calculation.
  final ({String org, String period}) preview;
  final AsyncValue<DepreciationPreview> value;

  /// Opens the asset card of [row] over the page; the calculation is requested
  /// again when it closes, whatever was saved in it.
  Future<void> _openAsset(
    BuildContext context,
    WidgetRef ref,
    DepreciationLine row,
  ) async {
    final id = row.assetId;
    if (id == null) return;
    await showCatalogItemDialog(context, type: fixedAssetCatalog, id: id);
    if (!context.mounted) return;
    ref.invalidate(depreciationPreviewProvider(preview));
  }

  @override
  Widget build(
    BuildContext context,
    WidgetRef ref,
  ) => AsyncView<DepreciationPreview>(
    value: value,
    onRetry: () => ref.invalidate(depreciationPreviewProvider(preview)),
    data: (p) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: DsPage.toolbar,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                'Розрахунок без запису: проводки сформує крок «Нарахування '
                'амортизації» під час закриття місяця. '
                '${AppCommands.byInput(context, keys: 'Enter чи подвійне клацання по рядку відкриває', touch: 'Торкніться рядка, щоб відкрити')} '
                'картку активу; після її закриття розрахунок оновиться.',
              ),
              for (final d in p.diagnostics)
                Padding(
                  padding: const EdgeInsets.only(top: DsSpace.sm),
                  child: Text(
                    d.message,
                    style: TextStyle(
                      color: d.severity == DiagnosticSeverity.error
                          ? Theme.of(context).colorScheme.error
                          : null,
                    ),
                  ),
                ),
            ],
          ),
        ),
        Expanded(
          child: GridSheet(
            margin: GridSheet.underToolbar,
            child: DenseTable<DepreciationLine>(
              key: const Key('depreciation-preview-rows'),
              rows: p.rows,
              autofocus: true,
              sortPrefsId: 'assets.depreciationPreview',
              onActivate: (_, row) => _openAsset(context, ref, row),
              emptyText: 'Активів для нарахування амортизації немає',
              columns: [
                GridColumn(
                  id: 'inventoryNumber',
                  role: ColumnRole.code,
                  label: 'Інв. №',
                  value: (r) => r.inventoryNumber,
                ),
                GridColumn(
                  id: 'asset',
                  label: 'Актив',
                  value: (r) => r.asset,
                  flex: 3,
                  essential: true,
                ),
                GridColumn(
                  id: 'method',
                  label: 'Метод',
                  value: (r) => r.method,
                  flex: 2,
                ),
                GridColumn(
                  id: 'expenseAccount',
                  role: ColumnRole.code,
                  label: 'Рахунок витрат',
                  value: (r) => r.expenseAccount,
                ),
                GridColumn(
                  id: 'cost',
                  role: ColumnRole.amount,
                  label: 'Вартість',
                  value: (r) => Fmt.amount(r.cost),
                ),
                GridColumn(
                  id: 'accumulatedBefore',
                  role: ColumnRole.amount,
                  label: 'Знос на початок',
                  value: (r) => Fmt.amount(r.accumulatedBefore),
                ),
                GridColumn(
                  id: 'accounting',
                  role: ColumnRole.amount,
                  label: 'Амортизація (БО)',
                  value: (r) => Fmt.amount(r.accounting),
                  essential: true,
                ),
                GridColumn(
                  id: 'tax',
                  role: ColumnRole.amount,
                  label: 'Амортизація (ПО)',
                  value: (r) => Fmt.amount(r.tax),
                  essential: true,
                ),
              ],
            ),
          ),
        ),
        Padding(
          padding: DsPage.body,
          child: Text(
            'Разом: бухгалтерська ${Fmt.amount(p.totalAccounting)} грн · '
            'податкова ${Fmt.amount(p.totalTax)} грн',
            key: const Key('depreciation-total'),
            textAlign: TextAlign.right,
            style: const TextStyle(
              fontWeight: DsFontWeight.strong,
              fontFeatures: AppTheme.tabularFigures,
            ),
          ),
        ),
      ],
    ),
  );
}
