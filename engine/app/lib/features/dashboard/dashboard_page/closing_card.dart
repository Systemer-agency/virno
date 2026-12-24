import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/period.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../closing/closing_api.dart';
import '../../closing/closing_models.dart';
import '../../closing/closing_month_grid.dart';
import '../../closing/closing_routes.dart';

// --- closing of the year -----------------------------------------------------

class DashboardClosingCard extends ConsumerWidget {
  const DashboardClosingCard({
    super.key,
    required this.org,
    required this.period,
  });

  final String org;
  final Period period;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final scheme = Theme.of(context).colorScheme;
    final key = (org: org, year: period.year);
    final status = ref.watch(closingStatusProvider(key));
    return TitledCard(
      key: const Key('dash-closing'),
      title: 'Закриття ${period.year} року',
      icon: Icons.lock_clock_outlined,
      actions: [
        keyedAction(
          TextButton(
            key: const Key('dash-closing-open'),
            onPressed: () => context.go(closingLocation(year: period.year)),
            child: const Text('Відкрити'),
          ),
        ),
      ],
      child: CompactAsync<ClosingYearStatus>(
        value: status,
        onRetry: () => ref.invalidate(closingStatusProvider(key)),
        data: (s) {
          final last = s.lastClosed;
          final attention = [
            for (final m in s.months)
              if (m.status == ClosingMonthStatus.needsReclose || m.hasErrors)
                m.period,
          ];
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  // The text beside the ring says the same in words.
                  ExcludeSemantics(
                    child: ProgressRing(
                      done: s.counts.closed,
                      total: s.counts.accounting,
                      child: Text(
                        '${s.counts.closed}/${s.counts.accounting}',
                        style: DsText.title(context)
                            .copyWith(fontFeatures: DsFont.tabularFigures),
                      ),
                    ),
                  ),
                  const SizedBox(width: DsSpace.xl),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          // The counts of the server: the months before the
                          // start of accounting are not «not closed».
                          '${closedCountText(s)}'
                          '${last == null ? '' : ', останній — ${last.period.label}'}'
                          '${accountingStartNote(s) == null ? '' : ' (${accountingStartNote(s)})'}',
                          key: const Key('dash-closing-summary'),
                        ),
                        if (attention.isNotEmpty)
                          Padding(
                            padding: const EdgeInsets.only(top: DsSpace.xs),
                            child: Text(
                              'Потребують уваги: ${periodList(attention)}',
                              style: TextStyle(color: scheme.warning),
                            ),
                          ),
                      ],
                    ),
                  ),
                ],
              ),
              const SizedBox(height: DsSpace.lg),
              ClosingMonthGrid(
                status: s,
                selected: period,
                compact: true,
                onSelect: (p) => context.go(closingLocation(period: p)),
              ),
            ],
          );
        },
      ),
    );
  }
}
