import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../core/theme/app_theme.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../closing/closing_api.dart';
import '../../closing/closing_models.dart';
import '../../closing/closing_month_grid.dart';
import '../../closing/closing_routes.dart';
import '../dashboard_data.dart';
import 'month_sentence.dart';

// --- the working month and its year ------------------------------------------

/// The year beside «Що зробити»: how the working month stands, in one sentence, and
/// under it the year as small tiles, where every closed month has its check mark.
/// The card is green while the month is closed. A tile opens the closing of its
/// month.
class DashboardClosingCard extends ConsumerWidget {
  const DashboardClosingCard({
    super.key,
    required this.dashKey,
    required this.documents,
  });

  final DashboardKey dashKey;

  /// The user may view the journal: the sentence counts the documents not
  /// posted.
  final bool documents;

  /// The height kept while the year loads: the sentence and the strip.
  static const double _height = 156;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final period = dashKey.period;
    final key = (org: dashKey.org, year: period.year);
    final status = ref.watch(closingStatusProvider(key));
    final unposted = documents
        ? ref.watch(unpostedDocsProvider(dashKey)).value?.total
        : null;
    final month = status.value?.month(period);
    final sentence = month == null
        ? null
        : MonthSentence.of(month, unposted: unposted);
    return TitledCard(
      key: const Key('dash-closing'),
      title: 'Закриття ${period.year} року',
      done: sentence?.checked ?? false,
      actions: [
        keyedAction(
          TextButton(
            key: const Key('dash-closing-open'),
            onPressed: () => context.go(closingLocation(year: period.year)),
            child: const Text('Відкрити →'),
          ),
        ),
      ],
      child: CompactAsync<ClosingYearStatus>(
        value: status,
        minHeight: _height,
        onRetry: () => ref.invalidate(closingStatusProvider(key)),
        data: (s) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: DsSpace.xl,
          children: [
            MonthSentenceBand(
              sentence:
                  sentence ??
                  MonthSentence.of(s.month(period), unposted: unposted),
              child: _summary(context, s),
            ),
            ClosingMonthGrid(
              status: s,
              selected: period,
              compact: true,
              onSelect: (p) => context.go(closingLocation(period: p)),
            ),
          ],
        ),
      ),
    );
  }

  Widget _summary(BuildContext context, ClosingYearStatus s) {
    final last = s.lastClosed;
    final start = accountingStartNote(s);
    final attention = [
      for (final m in s.months)
        if (m.status == ClosingMonthStatus.needsReclose || m.hasErrors)
          m.period,
    ];
    return Wrap(
      spacing: DsSpace.xl,
      runSpacing: DsSpace.xs,
      children: [
        Text(
          // The counts of the server: the months before the start of accounting
          // are not «not closed».
          '${closedCountText(s)}'
          '${last == null ? '' : ', останній — ${last.period.label}'}'
          '${start == null ? '' : ' ($start)'}',
          key: const Key('dash-closing-summary'),
        ),
        if (attention.isNotEmpty)
          Text(
            'Потребують уваги: ${periodList(attention)}',
            style: TextStyle(
              color: Theme.of(context).colorScheme.warning,
              fontWeight: DsFontWeight.strong,
            ),
          ),
      ],
    );
  }
}
