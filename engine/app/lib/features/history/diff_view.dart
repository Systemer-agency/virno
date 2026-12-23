import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/ui/ds/ds.dart';
import 'history_models.dart';

/// Label of a document status in a diff ([DocStatus], `deleted`).
String _statusText(Object? v) => switch (DocStatus.parse(v)) {
  DocStatus.posted => 'Проведено',
  DocStatus.draft => 'Чернетка',
  null => switch (v?.toString()) {
    'deleted' => 'Позначено на вилучення',
    null || '' => '—',
    final s => s,
  },
};

String _markText(Object? v) =>
    v == true ? 'позначено на вилучення' : 'без позначки';

/// «Версія 3 · Олег Петренко · 20.10.2026 10:42» / «незаписана форма».
String diffSideText(DiffSide? side, {String unsaved = 'незаписана форма'}) {
  if (side == null) return '';
  final v = side.version;
  if (v == null) return unsaved;
  return [
    'версія $v',
    side.user?.display ?? 'Система',
    if (side.changedAt.isNotEmpty) Fmt.dateTime(side.changedAt),
  ].join(' · ');
}

/// The difference between two versions, shared by documents and catalog items:
/// «Реквізити» as «Поле | Було | Стало», the tables with added (+), removed (−)
/// and changed (~) rows, and the computed totals. Fills the space it gets and
/// scrolls.
class DiffView extends StatelessWidget {
  const DiffView({super.key, required this.diff, this.showSides = true});

  final DiffResult diff;

  /// Shows «з … до …» above the changes.
  final bool showSides;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final children = <Widget>[
      if (showSides && (diff.from != null || diff.to != null))
        Padding(
          padding: const EdgeInsets.only(bottom: DsSpace.lg),
          child: Text(
            'Було: ${diffSideText(diff.from)}\nСтало: ${diffSideText(diff.to)}',
            key: const Key('diff-sides'),
            style: theme.textTheme.bodySmall,
          ),
        ),
    ];
    if (diff.isEmpty) {
      children.add(
        Text(
          diff.unchanged
              ? 'Вміст не змінено (лише перепроведення)'
              : 'Відмінностей немає',
          key: const Key('diff-unchanged'),
        ),
      );
    } else {
      final header = <DiffField>[
        if (diff.status case final s?)
          DiffField(
            path: 'status',
            label: 'Стан',
            beforeText: _statusText(s.before),
            afterText: _statusText(s.after),
          ),
        if (diff.deletionMark case final m?)
          DiffField(
            path: 'deletionMark',
            label: 'Позначка на вилучення',
            beforeText: _markText(m.before),
            afterText: _markText(m.after),
          ),
        ...diff.fields,
      ];
      if (header.isNotEmpty) {
        children
          ..add(_heading(context, 'Реквізити'))
          ..add(_FieldsTable(fields: header, key: const Key('diff-fields')));
      }
      for (final t in diff.tables) {
        if (t.rows.isEmpty) continue;
        children
          ..add(const SizedBox(height: DsSpace.lg))
          ..add(_heading(context, t.heading, key: Key('diff-table-${t.table}')))
          ..addAll([for (final r in t.rows) _RowChangeView(row: r)]);
      }
      if (diff.totals.isNotEmpty) {
        children
          ..add(const SizedBox(height: DsSpace.lg))
          ..add(_heading(context, 'Підсумки'))
          ..add(
            _FieldsTable(
              key: const Key('diff-totals'),
              fields: [
                for (final t in diff.totals)
                  DiffField(
                    path: t.path,
                    label: t.computed ? '${t.label} (розраховано)' : t.label,
                    beforeText: t.beforeText,
                    afterText: t.afterText,
                  ),
              ],
            ),
          );
      }
      children
        ..add(const SizedBox(height: DsSpace.lg))
        ..add(
          Text(
            'Назви елементів довідників показано за поточним станом. '
            'Проводки версій не порівнюються.',
            style: theme.textTheme.bodySmall?.copyWith(
              color: scheme.onSurfaceVariant,
            ),
          ),
        );
    }
    return ListView(
      padding: const EdgeInsets.all(DsSpace.xs),
      children: children,
    );
  }

  Widget _heading(BuildContext context, String text, {Key? key}) => Padding(
    key: key,
    padding: const EdgeInsets.only(bottom: DsSpace.xs),
    child: SectionTitle.minor(text),
  );
}

/// «Поле | Було | Стало» ([SimpleTable] of the design system); the new
/// value is emphasised.
class _FieldsTable extends StatelessWidget {
  const _FieldsTable({super.key, required this.fields});

  final List<DiffField> fields;

  static String _or(String t) => t.isEmpty ? '—' : t;

  @override
  Widget build(BuildContext context) => SimpleTable(
    columns: const [
      SimpleColumn('Поле', width: FlexColumnWidth(2)),
      SimpleColumn('Було', width: FlexColumnWidth(3)),
      SimpleColumn('Стало', width: FlexColumnWidth(3)),
    ],
    rows: [
      for (final f in fields)
        [
          SimpleCell(f.label),
          SimpleCell(_or(f.beforeText)),
          SimpleCell(_or(f.afterText), emphasis: true),
        ],
    ],
  );
}

/// One row of a table diff: «+ рядок 3: Номенклатура: Кава; …»,
/// «~ рядок 1: Ціна: 120,00 → 125,00».
class _RowChangeView extends StatelessWidget {
  const _RowChangeView({required this.row});

  final DiffRow row;

  @override
  Widget build(BuildContext context) {
    final tone = switch (row.change) {
      RowChange.added => StatusTone.success,
      RowChange.removed => StatusTone.error,
      RowChange.changed => StatusTone.info,
    };
    final details = row.change == RowChange.changed
        ? [
            for (final f in row.fields)
              '${f.label}: ${f.beforeText.isEmpty ? '—' : f.beforeText} → '
                  '${f.afterText.isEmpty ? '—' : f.afterText}',
          ]
        : [
            for (final v in row.values)
              if (v.text.isNotEmpty) '${v.label}: ${v.text}',
          ];
    return Padding(
      key: Key('diff-row-${row.change.name}-${row.number}'),
      padding: const EdgeInsets.only(bottom: DsSpace.xs),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 112,
            child: Align(
              alignment: Alignment.centerLeft,
              child: StatusPill(
                tone: tone,
                label: '${row.change.mark} рядок ${row.number}',
              ),
            ),
          ),
          Expanded(child: Text(details.join('; '))),
        ],
      ),
    );
  }
}
