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
  ClosingMonthStatus.open => DsIcons.lockOpen,
  ClosingMonthStatus.closed => DsIcons.check,
  ClosingMonthStatus.needsReclose => DsIcons.syncProblem,
  ClosingMonthStatus.beforeStart => DsIcons.clock,
};

StatusTone monthStatusTone(ClosingMonthStatus s) => switch (s) {
  ClosingMonthStatus.open ||
  ClosingMonthStatus.beforeStart => StatusTone.neutral,
  ClosingMonthStatus.closed => StatusTone.success,
  ClosingMonthStatus.needsReclose => StatusTone.warning,
};

/// The twelve months of a year, each with its closing: a closed month carries the
/// check mark, any other says its state in a word. Every month is a small tile, the
/// month at work the one with a line of ink round it.
/// The parent owns keyboard handling and selection.
class ClosingMonthGrid extends StatelessWidget {
  const ClosingMonthGrid({
    super.key,
    required this.status,
    required this.onSelect,
    this.selected,
    this.compact = false,
    this.focused = false,
  });

  final ClosingYearStatus status;
  final Period? selected;
  final ValueChanged<Period> onSelect;

  /// A strip (dashboard): the month and its mark, without the details of the
  /// full grid.
  final bool compact;

  /// Whether the keyboard is on the grid: the line of ink round the selected month
  /// is then a thick one.
  final bool focused;

  /// The narrowest cell of the strip and of the full grid, so that «Листопад»
  /// and «Закритий» are not cut in the full one.
  static const double _stripCell = 60;
  static const double _cell = 124;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final width = constraints.maxWidth;
      final gap = compact ? DsSpace.xs : CellTiles.gap;
      final fit = CellGrid.fitting(
        width,
        compact ? _stripCell : _cell,
        gap: gap,
      );
      // The columns part the year evenly: a half, a quarter, two months.
      final columns = const [
        12,
        6,
        4,
        3,
      ].firstWhere((c) => c <= fit, orElse: () => 2);
      final full = CellGrid.cellWidth(width, columns, gap: gap) >= _fullName;
      final cells = [
        for (final m in status.months)
          _MonthCell(
            month: m,
            selected: selected == m.period,
            focused: focused,
            compact: compact,
            fullName: full,
            onTap: () => onSelect(m.period),
          ),
      ];
      return Column(
        mainAxisSize: MainAxisSize.min,
        spacing: gap,
        children: [
          for (var r = 0; r < cells.length; r += columns)
            IntrinsicHeight(
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: gap,
                children: [
                  for (final c in cells.skip(r).take(columns))
                    Expanded(child: c),
                ],
              ),
            ),
        ],
      );
    },
  );

  /// The cell of the strip that holds the whole name of a month.
  static const double _fullName = 92;
}

class _MonthCell extends StatelessWidget {
  const _MonthCell({
    required this.month,
    required this.selected,
    required this.focused,
    required this.compact,
    required this.fullName,
    required this.onTap,
  });

  final ClosingMonth month;
  final bool selected;
  final bool focused;
  final bool compact;

  /// Whether the cell of a strip has room for «Листопад», not «Лис».
  final bool fullName;
  final VoidCallback onTap;

  String get _detail {
    final counts = month.counts;
    if (counts.errors > 0) return _errors;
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

  String get _errors =>
      counted(month.counts.errors, 'помилка', 'помилки', 'помилок');

  /// The state in the strip: the check mark of a closed month, a word for
  /// anything that waits for the accountant, nothing for a month to come.
  Widget _mark(BuildContext context) {
    final errors = month.hasErrors;
    if (!errors && month.status == ClosingMonthStatus.closed) {
      return const CheckMark();
    }
    if (!errors && month.status != ClosingMonthStatus.needsReclose) {
      return const SizedBox(height: DsStatus.icon);
    }
    return StatusGlyph(
      errors ? DsIcons.error : DsIcons.syncProblem,
      size: DsStatus.icon,
      color: Theme.of(context).colorScheme
          .toneColor(errors ? StatusTone.error : monthStatusTone(month.status)),
    );
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final corners = DsShape.of(context).radiusControl;
    final line = !selected
        ? DsLine.rule
        : focused
        ? DsLine.focus
        : DsLine.block;
    final tone = monthStatusTone(month.status);
    final errors = month.hasErrors;
    final done = month.status.isClosed || errors;
    final name = Period.monthNames[month.period.month - 1];
    final noteText = month.note?.text ?? '';
    final tooltip =
        '${month.period.label}: ${month.status.label}'
        '${_detail.isEmpty ? '' : ' · $_detail'}'
        '${noteText.isEmpty ? '' : '\n$noteText'}';
    final nameStyle = TextStyle(
      fontWeight: selected ? DsFontWeight.heading : null,
      color: selected || month.status.isClosed || errors
          ? null
          : scheme.onSurfaceVariant,
    );
    final content = compact
        ? Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                fullName ? name : shortMonthNames[month.period.month - 1],
                maxLines: 1,
                style: nameStyle,
              ),
              const SizedBox(height: DsSpace.sm),
              _mark(context),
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
              const SizedBox(height: DsSpace.xs),
              // Two lines: «Потребує перезакриття» in a cell of a window of
              // 1100–1280 px.
              StatusBadge(
                tone: tone,
                icon: monthStatusIcon(month.status),
                label: month.status.label,
                maxLines: 2,
              ),
              const SizedBox(height: DsSpace.xxs),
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
    // `action:month-<period>`: pressing the cell selects the month, and the cell
    // announces its name, status and detail.
    return withSemanticsId(
      'action:month-${month.period}',
      Tooltip(
        message: tooltip,
        child: Material(
          key: Key('month-${month.period}'),
          type: MaterialType.transparency,
          child: InkCell(
            onTap: onTap,
            radius: corners,
            child: DecoratedBox(
              // On a sheet a closed month is a pale tile; on the page itself every
              // tile is a sheet.
              decoration: BoxDecoration(
                color: selected
                    ? scheme.primaryContainer
                    : !compact
                    ? scheme.surface
                    : done
                    ? scheme.surfaceContainerLow
                    : null,
                borderRadius: BorderRadius.circular(corners),
                border: Border.all(
                  color: selected ? scheme.onSurface : scheme.outlineVariant,
                  width: line,
                ),
              ),
              child: Padding(
                padding: compact
                    ? const EdgeInsets.symmetric(vertical: DsSpace.lg)
                    : const EdgeInsets.all(DsSpace.lg),
                child: content,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
