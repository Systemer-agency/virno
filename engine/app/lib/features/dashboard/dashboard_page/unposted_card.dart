import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../shell/routes.dart';
import '../../documents/document_picture.dart';
import '../dashboard_data.dart';
import 'all_good.dart';

// --- unposted documents --------------------------------------------------------

class DashboardUnpostedCard extends ConsumerWidget {
  const DashboardUnpostedCard({super.key, required this.dashKey});

  final DashboardKey dashKey;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final docs = ref.watch(unpostedDocsProvider(dashKey));
    final total = docs.value?.total;
    final pictureOf = ref.watch(documentPictureProvider);
    return TitledCard(
      key: const Key('dash-unposted'),
      title: total == null || total == 0
          ? 'Непроведені документи'
          : 'Непроведені документи ($total)',
      padding: EdgeInsets.zero,
      actions: [
        keyedAction(
          TextButton(
            key: const Key('dash-unposted-journal'),
            onPressed: () => context.go(AppRoutes.documents),
            child: const Text('Журнал документів'),
          ),
        ),
      ],
      child: CompactAsync<Paged<DocListItem>>(
        value: docs,
        padding: TitledCard.bodyPadding,
        onRetry: () => ref.invalidate(unpostedDocsProvider(dashKey)),
        data: (page) {
          if (page.items.isEmpty) {
            return const Padding(
              padding: TitledCard.bodyPadding,
              child: DashboardAllGood(text: 'Усі документи періоду проведено'),
            );
          }
          final rows = page.items;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              DenseTable<DocListItem>(
                semanticsId: 'dashboard.unposted',
                key: const Key('unposted-table'),
                rows: rows,
                maxVisibleRows: rows.length,
                onActivate: (_, d) =>
                    unawaited(context.push(AppRoutes.document(d.id))),
                columns: [
                  GridColumn(
                    id: 'date',
                    role: ColumnRole.date,
                    label: 'Дата',
                    value: (d) => Fmt.date(d.date),
                  ),
                  GridColumn(
                    id: 'number',
                    role: ColumnRole.code,
                    label: DocNumber.label,
                    value: (d) => d.number,
                  ),
                  // The document type is what identifies the row, so it gets
                  // the larger share of the narrow card (two cards side by side
                  // at 1280), and «Вид документа» is not cut off beside the
                  // wider «Внутрішній №».
                  GridColumn(
                    id: 'typeLabel',
                    label: 'Вид документа',
                    value: (d) => d.typeLabel,
                    picture: (d) => pictureOf(d.type),
                    flex: 4,
                  ),
                  // Whom the documents concern, as their rows say
                  // (DocListItem.partyColumnLabel).
                  GridColumn(
                    id: 'counterparty',
                    label: DocListItem.partyColumnLabel(rows) ?? 'Контрагент',
                    value: (d) => d.counterparty ?? '',
                    flex: 3,
                  ),
                  GridColumn(
                    id: 'currency',
                    role: ColumnRole.amount,
                    label: 'Сума',
                    value: (d) => Fmt.amountIn(d.total, d.currency),
                  ),
                ],
              ),
              if (page.total > rows.length)
                Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: keyedAction(
                    TextButton(
                      key: const Key('dash-unposted-all'),
                      onPressed: () => context.go(
                        journalLocation(
                          status: DocStatus.draft,
                          from: dashKey.period.fromIso,
                          to: dashKey.period.toIso,
                        ),
                      ),
                      child: Text('Усі (${page.total}) →'),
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
