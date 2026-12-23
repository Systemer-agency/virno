import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/format/period.dart';
import '../../core/ui/ds/ds.dart';
import 'closing_models.dart';
import '../../core/format/plural.dart';

const shortMonthNames = [
  'Січ',
  'Лют',
  'Бер',
  'Кві',
  'Тра',
  'Чер',
  'Лип',
  'Сер',
  'Вер',
  'Жов',
  'Лис',
  'Гру',
];

IconData monthStatusIcon(ClosingMonthStatus s) => switch (s) {
  ClosingMonthStatus.open => Icons.lock_open_outlined,
  ClosingMonthStatus.closed => Icons.lock_outline,
  ClosingMonthStatus.needsReclose => Icons.sync_problem_outlined,
  ClosingMonthStatus.beforeStart => Icons.history_toggle_off,
};

StatusTone monthStatusTone(ClosingMonthStatus s) => switch (s) {
  ClosingMonthStatus.open ||
  ClosingMonthStatus.beforeStart => StatusTone.neutral,
  ClosingMonthStatus.closed => StatusTone.success,
  ClosingMonthStatus.needsReclose => StatusTone.warning,
};

/// Twelve month tiles of a year with their closing status. The parent owns
/// keyboard handling and selection.
class ClosingMonthGrid extends StatelessWidget {
  const ClosingMonthGrid({
    super.key,
    required this.status,
    required this.onSelect,
    this.selected,
    this.compact = false,
  });

  final ClosingYearStatus status;
  final Period? selected;
  final ValueChanged<Period> onSelect;

  /// One-line strip (dashboard) instead of the full grid.
  final bool compact;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final minTile = compact ? 44.0 : 112.0;
        // A phone: three or two in a row, a tile never narrower than [minTile],
        // so that «Листопад» and «Закритий» are not cut.
        final width = constraints.maxWidth;
        final perRow = width >= minTile * 12
            ? 12
            : width >= minTile * 6
            ? 6
            : width >= minTile * 4 || compact
            ? 4
            : width >= minTile * 3
            ? 3
            : 2;
        final rows = <Widget>[];
        for (var start = 0; start < 12; start += perRow) {
          final row = Row(
            // The tiles in a row are as tall as the tallest one, so a two-line
            // state does not make one tile taller than its neighbors (the
            // dashboard's one-line strip keeps its layout).
            crossAxisAlignment: compact
                ? CrossAxisAlignment.center
                : CrossAxisAlignment.stretch,
            children: [
              for (var i = start; i < start + perRow; i++)
                Expanded(
                  child: Padding(
                    padding: const EdgeInsets.all(2),
                    child: _MonthTile(
                      month: status.months[i],
                      selected: selected == status.months[i].period,
                      compact: compact,
                      onTap: () => onSelect(status.months[i].period),
                    ),
                  ),
                ),
            ],
          );
          rows.add(compact ? row : IntrinsicHeight(child: row));
        }
        return Column(mainAxisSize: MainAxisSize.min, children: rows);
      },
    );
  }
}

class _MonthTile extends StatelessWidget {
  const _MonthTile({
    required this.month,
    required this.selected,
    required this.compact,
    required this.onTap,
  });

  final ClosingMonth month;
  final bool selected;
  final bool compact;
  final VoidCallback onTap;

  String get _detail {
    final counts = month.counts;
    if (counts.errors > 0) {
      return counted(counts.errors, 'помилка', 'помилки', 'помилок');
    }
    // What changed, or why the program left the month.
    final note = month.note?.short;
    if (note != null && note.isNotEmpty) return note;
    if (month.status == ClosingMonthStatus.needsReclose) {
      return 'Є зміни після закриття';
    }
    final lock = month.lockDate;
    if ((month.status.isClosed || month.status.isBeforeStart) &&
        lock != null &&
        lock.isNotEmpty) {
      return 'Заборона до ${Fmt.date(lock)}';
    }
    if (counts.warnings > 0) {
      return counted(
        counts.warnings,
        'попередження',
        'попередження',
        'попереджень',
      );
    }
    return '';
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final tone = monthStatusTone(month.status);
    final color = scheme.toneColor(tone);
    final errors = month.hasErrors;
    // An open month is a plain tile; the others take their tone.
    final background = month.status == ClosingMonthStatus.open
        ? scheme.surface
        : scheme.toneContainer(tone);
    final name = Period.monthNames[month.period.month - 1];
    final noteText = month.note?.text ?? '';
    final tooltip =
        '${month.period.label}: ${month.status.label}'
        '${_detail.isEmpty ? '' : ' · $_detail'}'
        '${noteText.isEmpty ? '' : '\n$noteText'}';
    final border = selected
        ? Border.all(color: scheme.primary, width: 2)
        : Border.all(
            color: errors ? scheme.error : scheme.outlineVariant,
            width: errors ? 1.5 : 1,
          );
    final content = compact
        ? Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                shortMonthNames[month.period.month - 1],
                style: const TextStyle(fontSize: DsFontSize.caption),
              ),
              Icon(
                errors ? Icons.error_outline : monthStatusIcon(month.status),
                size: DsStatus.icon,
                color: errors ? scheme.toneColor(StatusTone.error) : color,
              ),
            ],
          )
        : Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(fontWeight: DsFontWeight.strong),
              ),
              const SizedBox(height: 2),
              // Two lines: «Потребує перезакриття» in a tile of a window of
              // 1100–1280 px.
              StatusBadge(
                tone: tone,
                icon: monthStatusIcon(month.status),
                label: month.status.label,
                maxLines: 2,
              ),
              Text(
                _detail,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: DsFontSize.small,
                  color: errors
                      ? scheme.toneColor(StatusTone.error)
                      : scheme.onSurfaceVariant,
                ),
              ),
            ],
          );
    // `action:month-<period>`: pressing the tile selects the month, and the
    // tile announces its name, status and detail.
    return withSemanticsId(
      'action:month-${month.period}',
      Tooltip(
        message: tooltip,
        child: Material(
          key: Key('month-${month.period}'),
          color: background,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(
              DsShape.of(context).radiusControl,
            ),
          ),
          child: InkWell(
            borderRadius: BorderRadius.circular(
              DsShape.of(context).radiusControl,
            ),
            onTap: onTap,
            child: Container(
              padding: compact
                  ? const EdgeInsets.symmetric(vertical: 4)
                  : const EdgeInsets.fromLTRB(8, 6, 8, 6),
              decoration: BoxDecoration(
                border: border,
                borderRadius: BorderRadius.circular(
                  DsShape.of(context).radiusControl,
                ),
              ),
              child: content,
            ),
          ),
        ),
      ),
    );
  }
}
