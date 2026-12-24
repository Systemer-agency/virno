import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/json.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/actions/push_page.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/session.dart';
import '../../../shell/routes.dart';
import '../../help/help_link.dart';

/// A difference between the incremental costing and a full recalculation
/// (`inventory.costing.check` → `diffs[]`).
class CostingDiff {
  const CostingDiff({
    required this.date,
    required this.message,
    this.docId,
    this.document,
    this.item = '',
    this.warehouse = '',
  });

  factory CostingDiff.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return CostingDiff(
      date: r.stringOr('date', ''),
      message: r.stringOr('message', ''),
      docId: r.optString('docId'),
      document: r.optString('document'),
      item: r.stringOr(r'item$', ''),
      warehouse: r.stringOr(r'warehouse$', ''),
    );
  }

  final String date;
  final String message;
  final String? docId;
  final String? document;
  final String item;
  final String warehouse;
}

/// `inventory.costing.check`.
class CostingCheck {
  const CostingCheck({required this.ok, this.diffs = const []});

  factory CostingCheck.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return CostingCheck(
      ok: r.boolOr('ok', false),
      diffs: [for (final d in r.mapList('diffs')) CostingDiff.fromJson(d)],
    );
  }

  final bool ok;
  final List<CostingDiff> diffs;
}

/// `inventory.costing.check` of the organization [org].
final costingCheckProvider = FutureProvider.autoDispose
    .family<CostingCheck, String>((ref, org) async {
      final json = asJsonMap(
        await ref.watch(rpcProvider).call('inventory.costing.check', {
          'org': org,
        }),
        'inventory.costing.check',
      );
      return CostingCheck.fromJson(json);
    });

/// «Перевірка собівартості» (`inventory.costing.check`): compares the stored
/// (incremental) cost of goods with a full recalculation from scratch and, when
/// they differ, offers the full recalculation
/// (`inventory.costing.recalculate`).
///
/// A page of the shell, opened over the «Склад» page or over «Закриття
/// періоду»; «←», Esc and Alt+← go back there. A difference opens its document
/// over the page (Enter, a double click), and the check is run again when the
/// document closes. Ctrl+Shift+F5 is «Перевірити ще раз».
class CostingCheckPage extends ConsumerStatefulWidget {
  const CostingCheckPage({super.key});

  @override
  ConsumerState<CostingCheckPage> createState() => _CostingCheckPageState();
}

class _CostingCheckPageState extends ConsumerState<CostingCheckPage> {
  static const _help = PageHelpTopic('inventory');

  String? _recalcSummary;

  Future<String?> _recalculate(String org) async {
    final r = JsonReader(
      asJsonMap(
        await ref.read(rpcProvider).call('inventory.costing.recalculate', {
          'org': org,
        }),
        'inventory.costing.recalculate',
      ),
    );
    if (!mounted) return null;
    setState(
      () => _recalcSummary =
          'Собівартість перераховано з першого відкритого дня: позицій '
          '(склад × товар) — ${r.intOr('keys', 0)}, переписано записів — '
          '${r.intOr('changedEntries', 0)}.',
    );
    ref.invalidate(costingCheckProvider(org));
    return null;
  }

  /// Opens the document of a difference over the page; the check is run again
  /// when it closes (the document may have been posted anew).
  Future<void> _open(String org, CostingDiff diff) async {
    final id = diff.docId;
    if (id == null) return;
    await pushPage<void>(context, AppRoutes.document(id));
    if (!mounted) return;
    ref.invalidate(costingCheckProvider(org));
  }

  @override
  Widget build(BuildContext context) {
    final org = ref.watch(activeOrgIdProvider);
    final value = org == null ? null : ref.watch(costingCheckProvider(org));
    final checking = value == null || value.isLoading;
    const busyReason = 'Триває перевірка собівартості';
    return HelpTopicScope(
      topic: _help,
      child: ActionHost(
        actions: [
          AppAction(
            id: 'recalculate',
            label: 'Перерахувати собівартість',
            icon: Icons.calculate_outlined,
            enabled: !checking,
            disabledReason: busyReason,
            run: () => _recalculate(org!),
          ),
          AppAction(
            id: 'recheck',
            label: 'Перевірити ще раз',
            icon: Icons.refresh,
            shortcut: AppCommands.refresh,
            enabled: !checking,
            disabledReason: busyReason,
            run: () async {
              ref.invalidate(costingCheckProvider(org!));
              return null;
            },
          ),
        ],
        child: PageFrame(
          key: const Key('costing-check'),
          title: 'Перевірка собівартості',
          subtitle: ref.watch(activeOrganizationProvider).value?.name,
          busy: value != null && value.isLoading && value.hasValue,
          actions: const [
            ActionButtons(),
            HelpTopicButton(topic: _help, section: 'inventory'),
          ],
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: DsPage.toolbar,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    const Text(
                      'Собівартість списання рахується під час проведення '
                      'кожного документа. Перевірка порівнює її з повним '
                      'перерахунком усіх рухів товарів.',
                    ),
                    if (_recalcSummary case final s?)
                      Padding(
                        padding: const EdgeInsets.only(top: DsSpace.md),
                        child: Text(
                          s,
                          key: const Key('costing-recalc-summary'),
                        ),
                      ),
                  ],
                ),
              ),
              Expanded(
                child: org == null || value == null
                    ? const EmptyState(
                        icon: Icons.domain_disabled_outlined,
                        message: 'Немає організацій. Створіть організацію.',
                      )
                    : AsyncView(
                        value: value,
                        onRetry: () =>
                            ref.invalidate(costingCheckProvider(org)),
                        data: (check) => _CheckResult(
                          check: check,
                          onOpen: (d) => _open(org, d),
                        ),
                      ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// «Розбіжностей немає» or the table of the differences, each opening its
/// document.
class _CheckResult extends StatelessWidget {
  const _CheckResult({required this.check, required this.onOpen});

  final CostingCheck check;
  final ValueChanged<CostingDiff> onOpen;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    if (check.ok) {
      // With no table to take the keyboard, the result takes it, so that the
      // page's keys (Ctrl+Shift+F5, Esc) work immediately, without a click: the
      // route's focus alone does not pass them to the page's actions
      // (ActionHost).
      return Focus(
        autofocus: true,
        child: Padding(
          padding: DsPage.body,
          child: Row(
            key: const Key('costing-ok'),
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Icon(Icons.check_circle, color: scheme.primary),
              const SizedBox(width: DsSpace.md),
              const Expanded(
                child: Text(
                  'Розбіжностей немає: собівартість, розрахована під час '
                  'проведення, збігається з повним перерахунком.',
                ),
              ),
            ],
          ),
        ),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: DsPage.toolbar,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                'Знайдено розбіжностей: ${check.diffs.length}',
                key: const Key('costing-diff-count'),
                style: TextStyle(
                  color: scheme.error,
                  fontWeight: DsFontWeight.strong,
                ),
              ),
              Text(
                '${AppCommands.byInput(context, keys: 'Enter чи подвійне клацання по рядку відкриває', touch: 'Торкніться рядка, щоб відкрити')} '
                'документ; після його закриття перевірка повториться.',
              ),
            ],
          ),
        ),
        const SizedBox(height: DsSpace.md),
        Expanded(
          child: GridSheet(
            margin: GridSheet.underToolbar,
            child: DenseTable<CostingDiff>(
              key: const Key('costing-diffs'),
              rows: check.diffs,
              autofocus: true,
              sortPrefsId: 'inventory.costingCheck',
              onActivate: (_, d) => onOpen(d),
              columns: [
                GridColumn(
                  id: 'date',
                  role: ColumnRole.date,
                  label: 'Дата',
                  value: (d) => Fmt.date(d.date),
                  essential: true,
                ),
                GridColumn(
                  id: 'document',
                  label: 'Документ',
                  value: (d) => d.document ?? '',
                  flex: 2,
                  essential: true,
                ),
                GridColumn(
                  id: 'item',
                  label: 'Товар',
                  value: (d) => d.item,
                  flex: 2,
                ),
                GridColumn(
                  id: 'warehouse',
                  label: 'Склад',
                  value: (d) => d.warehouse,
                  flex: 2,
                ),
                GridColumn(
                  id: 'message',
                  label: 'Розбіжність',
                  value: (d) => d.message,
                  flex: 3,
                  essential: true,
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
