// The dashboard panel «Реєстрація податкових накладних» (`vat`'s addition to
// the dashboardPanel slot, vat_contributions.dart) shows the open tax invoices
// of the working period and of the month before it, by their ЄРПН registration
// deadline.
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/theme/app_theme.dart';
import '../../core/ui/async_view/async_view.dart';
import '../../core/ui/dense_table/dense_table.dart';
import '../../shell/routes.dart';
import '../dashboard/dashboard_data.dart';
import '../dashboard/dashboard_page/all_good.dart';
import 'vat_models.dart' show ErpnStatusOrNewer, erpnStatusOf;
import 'vat_routes.dart';
import '../../core/session_epoch.dart';

/// ЄРПН status of a tax invoice (wire codes of mod-vat).
String vatStatusLabel(String status) => erpnStatusOf(status).labelOr(status);

/// Registration deadline of a tax invoice (`vat.deadline.list`).
class VatDashDeadline {
  const VatDashDeadline({
    required this.docId,
    required this.number,
    required this.deadline,
    required this.status,
    this.date,
    this.counterparty,
  });

  factory VatDashDeadline.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VatDashDeadline(
      docId: r.requireString('docId'),
      number: r.stringOr('number', ''),
      deadline: r.requireString('deadline'),
      status: r.stringOr('status', ''),
      date: r.optString('date'),
      counterparty: r.optString(r'counterparty$'),
    );
  }

  final String docId;
  final String number;

  /// Last day of registration `YYYY-MM-DD`.
  final String deadline;
  final String status;
  final String? date;
  final String? counterparty;

  /// Registered invoices (and adjustments waiting for the buyer) need no
  /// action from the seller.
  bool get isOpen => erpnStatusOf(status).isOpen;

  /// Whole days from [today] to the deadline (negative when overdue);
  /// `null` when a date cannot be parsed.
  int? daysLeft(DateTime today) {
    final d = Fmt.parseIso(deadline);
    if (d == null) return null;
    final t = DateTime(today.year, today.month, today.day);
    // Calendar-day difference, immune to DST shifts.
    return DateTime.utc(
      d.year,
      d.month,
      d.day,
    ).difference(DateTime.utc(t.year, t.month, t.day)).inDays;
  }
}

/// `сьогодні`, `залишилось 3 дн.`, `прострочено на 2 дн.`.
String deadlineText(int? days) {
  if (days == null) return '';
  if (days == 0) return 'сьогодні';
  if (days > 0) return 'залишилось $days дн.';
  return 'прострочено на ${-days} дн.';
}

/// The date range of tax invoices relevant in the working period: invoices from
/// the second half of the previous month have until the 15th of the working
/// month to be registered, so the window starts at the previous month.
({String from, String to}) vatDeadlineWindow(Period period) =>
    (from: period.previous().fromIso, to: period.toIso);

/// Open (not registered) invoices of [vatDeadlineWindow], earliest deadline
/// first.
final vatDashDeadlinesProvider = FutureProvider.autoDispose
    .family<List<VatDashDeadline>, DashboardKey>((ref, key) async {
      keepForSession(ref);
      reloadOnChanges(ref, dashboardChanged);
      final window = vatDeadlineWindow(key.period);
      final list = asJsonList(
        await ref.watch(rpcProvider).call('vat.deadline.list', {
          'org': key.org,
          'from': window.from,
          'to': window.to,
        }),
        'vat.deadline.list',
      );
      final all = [
        for (final j in list)
          VatDashDeadline.fromJson(asJsonMap(j, 'vat.deadline.list')),
      ];
      return all.where((d) => d.isOpen).toList()
        ..sort((a, b) => a.deadline.compareTo(b.deadline));
    });

// --- the panel ---------------------------------------------------------------

/// Registration deadlines of tax invoices; shown to VAT payers only.
class DashboardVatCard extends ConsumerWidget {
  const DashboardVatCard({super.key, required this.dashKey});

  final DashboardKey dashKey;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final scheme = Theme.of(context).colorScheme;
    final deadlines = ref.watch(vatDashDeadlinesProvider(dashKey));
    final todayIso = ref.watch(systemInfoProvider).value?.today;
    final today = Fmt.parseIso(todayIso) ?? DateTime.now();
    return TitledCard(
      key: const Key('dash-vat'),
      title: 'Реєстрація податкових накладних',
      icon: DsIcons.receipt,
      padding: EdgeInsets.zero,
      actions: [
        keyedAction(
          TextButton(
            key: const Key('dash-vat-open'),
            onPressed: () => context.go(VatRoutes.root),
            child: const Text('Розділ ПДВ'),
          ),
        ),
      ],
      child: CompactAsync<List<VatDashDeadline>>(
        value: deadlines,
        padding: TitledCard.bodyPadding,
        onRetry: () => ref.invalidate(vatDashDeadlinesProvider(dashKey)),
        data: (list) {
          if (list.isEmpty) {
            return const Padding(
              padding: TitledCard.bodyPadding,
              child: DashboardAllGood(
                text: 'Незареєстрованих податкових накладних немає',
              ),
            );
          }
          final overdue = list
              .where((d) => (d.daysLeft(today) ?? 0) < 0)
              .length;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: DsSpace.xl,
                  vertical: DsSpace.lg,
                ),
                child: Text(
                  'Очікують реєстрації: ${list.length}'
                  '${overdue > 0 ? ', з них прострочено: $overdue' : ''}',
                  key: const Key('vat-summary'),
                  style: TextStyle(
                    color: overdue > 0 ? scheme.error : null,
                    fontWeight: DsFontWeight.strong,
                  ),
                ),
              ),
              DenseTable<VatDashDeadline>(
                semanticsId: 'dashboard.vatDeadlines',
                key: const Key('vat-table'),
                rows: list,
                maxVisibleRows: 8,
                onActivate: (_, d) =>
                    unawaited(context.push(AppRoutes.document(d.docId))),
                columns: [
                  GridColumn(
                    id: 'number',
                    // What the invoice is told by: never cut.
                    role: ColumnRole.code,
                    label: 'ПН',
                    value: (d) => d.number,
                  ),
                  GridColumn(
                    id: 'deadline',
                    role: ColumnRole.code,
                    label: 'Граничний строк',
                    value: (d) => Fmt.date(d.deadline),
                  ),
                  GridColumn(
                    id: 'daysLeft',
                    // The delay is what the row is read for: never cut.
                    role: ColumnRole.code,
                    strong: true,
                    label: 'Залишилось',
                    value: (d) => deadlineText(d.daysLeft(today)),
                    builder: (context, d) {
                      final days = d.daysLeft(today);
                      return Text(
                        deadlineText(days),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          color: days == null
                              ? null
                              : days < 0
                              ? scheme.error
                              : days <= 3
                              ? scheme.warning
                              : null,
                          fontWeight: days != null && days <= 3
                              ? DsFontWeight.strong
                              : null,
                        ),
                      );
                    },
                  ),
                  GridColumn(
                    id: 'status',
                    label: 'Стан ЄРПН',
                    value: (d) => vatStatusLabel(d.status),
                    flex: 3,
                  ),
                ],
              ),
              if (list.length > 8)
                Align(
                  alignment: Alignment.centerLeft,
                  child: keyedAction(
                    TextButton(
                      key: const Key('dash-vat-all'),
                      onPressed: () => context.go(VatRoutes.root),
                      child: Text('Усі (${list.length}) →'),
                    ),
                  ),
                ),
            ],
          );
        },
      ),
    );
  }
}
