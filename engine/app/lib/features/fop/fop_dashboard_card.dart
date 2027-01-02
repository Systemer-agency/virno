import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/format/period.dart';
import '../../core/session.dart';
import '../../core/ui/async_view/async_view.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/overflow_text/overflow_text.dart';
import 'fop_api.dart';
import 'fop_page/fop_page.dart';
import 'fop_panel_title.dart';
import 'fop_routes.dart';

/// The widest the button that opens the panel is in the title of the card on a
/// phone, and its share of a wider card.
const double _openOnPhone = 180;
const double _openShare = 0.6;

/// Tiles of «Головна» for a payer of the single tax: the use
/// of the income limit, the nearest payments and the next declaration.
class FopDashboardCard extends ConsumerWidget {
  const FopDashboardCard({super.key, required this.org, required this.period});

  final String org;
  final Period period;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final theme = Theme.of(context);
    final date = fopPanelDate(period, WorkingPeriodNotifier.now());
    final status = ref.watch(fopStatusProvider((org: org, date: date)));
    final calendar = ref.watch(
      fopCalendarProvider((org: org, year: period.year)),
    );
    return LayoutBuilder(
      builder: (context, box) => TitledCard(
        key: const Key('dashboard-fop'),
        title: 'Єдиний податок',
        actions: [
          // `action:dashboard-fop-open`: a script reads and presses the button by
          // its address, not from a screenshot. The server's label is long
          // («Панель платника єдиного податку: ліміт, податки, строки»), so the
          // button keeps its share of the title row and the rest of the label is
          // shown on hover; shown whole, it would push the row past the card on a
          // phone.
          ConstrainedBox(
            constraints: BoxConstraints(
              maxWidth: DsBreakpoint.isPhone(box.maxWidth)
                  ? _openOnPhone
                  : box.maxWidth * _openShare,
            ),
            child: keyedAction(
              TextButton(
                key: const Key('dashboard-fop-open'),
                onPressed: () => context.go(FopRoutes.root),
                // The panel as the menu of the server names it for the
                // organization.
                child: OverflowText(
                  ref.watch(singleTaxPanelTitleProvider) ?? 'Відкрити панель',
                ),
              ),
            ),
          ),
        ],
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            CompactAsync<FopStatus>(
              value: status,
              onRetry: () =>
                  ref.invalidate(fopStatusProvider((org: org, date: date))),
              data: (s) {
                final l = s.limit;
                if (!s.payer) {
                  return Text(
                    'Немає документа «Податковий статус» на ${Fmt.date(date)}',
                    style: TextStyle(color: theme.colorScheme.error),
                  );
                }
                if (l == null || l.limit == null) {
                  return Text(s.label ?? '');
                }
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Ліміт: ${Fmt.amount(l.income)} з ${Fmt.amount(l.limit)} '
                      '(${Fmt.decimal(l.share ?? '0')} %)',
                      key: const Key('dashboard-fop-limit'),
                    ),
                    const SizedBox(height: 4),
                    LinearProgressIndicator(
                      value: limitFraction(l),
                      minHeight: 6,
                      color: l.exceededOn != null
                          ? theme.colorScheme.error
                          : null,
                    ),
                  ],
                );
              },
            ),
            const SizedBox(height: 8),
            CompactAsync<List<FopObligation>>(
              value: calendar,
              onRetry: () => ref.invalidate(
                fopCalendarProvider((org: org, year: period.year)),
              ),
              data: (all) {
                final next = upcomingObligations(all, date, limit: 3);
                if (next.isEmpty) {
                  return const Text('Найближчих платежів і звітів немає');
                }
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (final o in next)
                      Text(
                        o.upcomingLine,
                        style: o.due.compareTo(date) < 0
                            ? TextStyle(color: theme.colorScheme.error)
                            : null,
                      ),
                  ],
                );
              },
            ),
          ],
        ),
      ),
    );
  }
}
