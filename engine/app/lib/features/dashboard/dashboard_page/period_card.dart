import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/period_lock.dart';
import '../../../core/session.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../closing/closing_api.dart';
import '../../closing/closing_models.dart';
import '../../closing/closing_month_grid.dart';
import '../../closing/closing_routes.dart';
import '../dashboard_data.dart';

// --- working period ------------------------------------------------------------

class DashboardPeriodCard extends ConsumerWidget {
  const DashboardPeriodCard({
    super.key,
    required this.org,
    required this.period,
    this.closing = true,
  });

  final String org;
  final Period period;

  /// «…» for a value still loading, shown only past the loading threshold
  /// ([DsLoadingDelay]); a quick response takes its place immediately.
  static const _waiting = DsLoadingDelay(child: Text('…'));

  /// The user may view the month closing: the month's state, its diagnostics
  /// and «До закриття». Without that right the card omits them and does not
  /// request them from the server.
  final bool closing;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final scheme = Theme.of(context).colorScheme;
    final AsyncValue<ClosingYearStatus?> status = closing
        ? ref.watch(closingStatusProvider((org: org, year: period.year)))
        : const AsyncData(null);
    final lock = ref.watch(periodLockProvider(org));
    final unposted = ref.watch(
      unpostedDocsProvider((org: org, period: period)),
    );
    final today = ref.watch(systemInfoProvider).value?.today;
    final businessToday = ref.watch(businessTodayProvider);
    final outside = ref.watch(
      draftsOutsidePeriodProvider((org: org, period: period)),
    );
    final month = status.value?.month(period);
    // Shows the date for new documents next to the working period.
    final draft = switch (lock) {
      AsyncData(:final value) => draftDateFor(period, businessToday, value),
      _ => null,
    };
    return TitledCard(
      key: const Key('dash-period'),
      title: 'Поточний період',
      icon: Icons.event_note_outlined,
      actions: [
        if (closing)
          keyedAction(
            TextButton(
              key: const Key('dash-period-closing'),
              onPressed: () => context.go(closingLocation(period: period)),
              child: const Text('До закриття'),
            ),
          ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          KeyValueLine(
            key: const Key('dash-period-month'),
            label: 'Місяць',
            value: period.label,
          ),
          if (!closing)
            const SizedBox.shrink()
          else if (status.hasError && month == null)
            ErrorPanel(
              error: status.error!,
              compact: true,
              onRetry: () => ref.invalidate(
                closingStatusProvider((org: org, year: period.year)),
              ),
            )
          else
            KeyValueLine(
              key: const Key('dash-period-status'),
              label: 'Стан місяця',
              // `closing.month.list` takes a while on a large database or a Pi,
              // so «…» is shown past the threshold until it responds.
              valueChild: month == null && status.isLoading ? _waiting : null,
              value: month?.status.label ?? '',
              valueColor: month == null
                  ? null
                  : scheme.toneColor(monthStatusTone(month.status)),
            ),
          if (month != null && !month.counts.isEmpty)
            KeyValueLine(
              label: 'Діагностика закриття',
              value: month.counts.summary,
              valueColor: month.counts.errors > 0
                  ? scheme.error
                  : scheme.warning,
            ),
          KeyValueLine(
            key: const Key('dash-lock'),
            label: 'Дата заборони змін',
            valueChild: !lock.hasValue && !lock.hasError ? _waiting : null,
            // A reload keeps the date on the screen.
            value: switch (lock) {
              AsyncError(:final error) => describeError(error),
              AsyncValue(hasValue: true, :final value) =>
                value == null ? 'не встановлено' : Fmt.date(value),
              _ => '',
            },
          ),
          KeyValueLine(
            key: const Key('dash-unposted-count'),
            label: 'Непроведені документи',
            valueChild: !unposted.hasValue && !unposted.hasError
                ? _waiting
                : null,
            value: switch (unposted) {
              AsyncError() => 'немає даних',
              AsyncValue(hasValue: true, :final value) => '${value?.total}',
              _ => '',
            },
            valueColor: (unposted.value?.total ?? 0) > 0
                ? scheme.warning
                : null,
          ),
          if (outside.value case final o? when o.count > 0)
            _OutsideDraftsLine(drafts: o),
          if (draft != null)
            KeyValueLine(
              key: const Key('dash-new-date'),
              label: 'Нові документи датуються',
              value: draft.outsidePeriod
                  ? '${Fmt.date(businessToday)} (поза робочим періодом)'
                  : Fmt.date(draft.date),
              valueColor: draft.outsidePeriod ? scheme.warning : null,
            ),
          if (today != null)
            KeyValueLine(label: 'Дата сервера', value: Fmt.date(today)),
        ],
      ),
    );
  }
}

/// «Поза робочим періодом: N чернеток →»: each link opens the journal with
/// exactly the drafts it counts (the days before the period or the days after
/// it), never the drafts of the period itself.
class _OutsideDraftsLine extends StatelessWidget {
  const _OutsideDraftsLine({required this.drafts});

  final OutsideDrafts drafts;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final link = TextStyle(
      color: scheme.primary,
      fontWeight: DsFontWeight.medium,
    );
    void open(({String from, String to}) r) => context.go(
      journalLocation(status: DocStatus.draft, from: r.from, to: r.to),
    );
    final before = drafts.beforeRange;
    final after = drafts.afterRange;
    final count = '${drafts.count} ${draftsWord(drafts.count)}';
    if (before == null || after == null) {
      final range = (before ?? after)!;
      return InkWell(
        key: const Key('dash-outside-drafts'),
        onTap: () => open(range),
        child: KeyValueLine(
          label: 'Поза робочим періодом',
          value: '$count →',
          valueColor: scheme.primary,
        ),
      );
    }
    return KeyValueLine(
      key: const Key('dash-outside-drafts'),
      label: 'Поза робочим періодом',
      valueChild: Wrap(
        children: [
          Text(
            '$count: ',
            style: const TextStyle(fontWeight: DsFontWeight.medium),
          ),
          InkWell(
            key: const Key('dash-outside-drafts-before'),
            onTap: () => open(before),
            child: Text('${drafts.before} раніше →', style: link),
          ),
          const Text(' · '),
          InkWell(
            key: const Key('dash-outside-drafts-after'),
            onTap: () => open(after),
            child: Text('${drafts.after} пізніше →', style: link),
          ),
        ],
      ),
    );
  }
}
