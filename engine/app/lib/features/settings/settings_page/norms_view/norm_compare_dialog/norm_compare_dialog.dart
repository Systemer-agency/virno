import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../../core/format/formatters.dart';
import '../../../../../core/json.dart';
import '../../../../../core/ui/async_view/async_view.dart';
import '../../../../../core/ui/dense_table/dense_table.dart';
import '../../../../../core/ui/ds/ds.dart';
import '../../../settings_api.dart';

/// `norms.versions.diff` of a redaction of a list with the previous one
/// calculations see.
final normCompareProvider = FutureProvider.autoDispose
    .family<NormListDiff, NormVersion>(
      (ref, v) => ref.watch(settingsApiProvider).compareNormVersions(v),
    );

/// A row of the comparison: what happened to it and its cells.
typedef NormDiffRow = ({String change, JsonMap row, JsonMap? before});

/// «Порівняти редакції» of a list: the rows that redaction [version] added,
/// removed and changed compared with the previous one; a changed cell shows
/// «було → стало». The server does the comparison, and the dialog only shows
/// it.
class NormCompareDialog extends ConsumerWidget {
  const NormCompareDialog({super.key, required this.version});

  final NormVersion version;

  static List<NormDiffRow> rowsOf(NormListDiff d) => [
    for (final r in d.added) (change: 'Додано', row: r, before: null),
    for (final r in d.removed) (change: 'Прибрано', row: r, before: null),
    for (final c in d.changed)
      (change: 'Змінено', row: c.after, before: c.before),
  ];

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final diff = ref.watch(normCompareProvider(version));
    return AppDialog(
      key: const Key('norm-compare-dialog'),
      semanticsId: 'norm-compare',
      title: 'Порівняння редакцій з ${Fmt.date(version.validFrom)}',
      size: DialogSize.large,
      closeButton: true,
      dismiss: DialogDismiss.close,
      scrollable: false,
      child: AsyncView<NormListDiff>(
        value: diff,
        onRetry: () => ref.invalidate(normCompareProvider(version)),
        data: (d) {
          final before = d.before;
          final rows = rowsOf(d);
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                before == null
                    ? 'Перша редакція: усі рядки додано.'
                    : 'Редакція з ${Fmt.date(d.after.validFrom)} '
                          '(${d.after.origin.label.toLowerCase()}) проти '
                          'редакції з ${Fmt.date(before.validFrom)} '
                          '(${before.origin.label.toLowerCase()}): додано '
                          '${d.added.length}, прибрано ${d.removed.length}, '
                          'змінено ${d.changed.length}, без змін '
                          '${d.unchanged}.',
                key: const Key('norm-compare-summary'),
              ),
              const SizedBox(height: DsSpace.md),
              Expanded(
                child: DenseTable<NormDiffRow>(
                  semanticsId: 'norms.compare',
                  key: const Key('norm-compare-table'),
                  rows: rows,
                  emptyText: 'Редакції однакові',
                  columns: [
                    GridColumn(
                      id: 'change',
                      role: ColumnRole.code,
                      label: 'Зміна',
                      value: (r) => r.change,
                    ),
                    for (final c in d.columns)
                      GridColumn(
                        id: c.name,
                        label: c.label,
                        value: (r) {
                          final now = c.cell(r.row[c.name]);
                          final was = r.before;
                          if (was == null) return now;
                          final old = c.cell(was[c.name]);
                          return old == now ? now : '$old → $now';
                        },
                        flex: 2,
                      ),
                  ],
                ),
              ),
            ],
          );
        },
      ),
    );
  }
}
