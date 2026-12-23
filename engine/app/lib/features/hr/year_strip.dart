import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/ui/ds/ds.dart';

/// How a span of days is drawn on a [YearStrip].
enum YearSpanKind {
  /// Planned (the vacation schedule): an outline.
  planned,

  /// Taken (a posted vacation or another absence): a fill.
  actual,
}

/// Days [from]…[to] (`YYYY-MM-DD`) on a [YearStrip].
class YearSpan {
  const YearSpan({
    required this.from,
    required this.to,
    this.kind = YearSpanKind.actual,
    this.conflict = false,
    this.label = '',
  });

  final String from;
  final String to;
  final YearSpanKind kind;

  /// Overlaps another span of the same person, so it is drawn in the error
  /// colour.
  final bool conflict;
  final String label;
}

/// A strip of the twelve months of [year] with [spans]: planned ones
/// outlined, taken ones filled, overlaps red.
class YearStrip extends StatelessWidget {
  const YearStrip({super.key, required this.year, required this.spans});

  final int year;
  final List<YearSpan> spans;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final series = DsColors.of(context).chartSeries;
    final tooltip = [
      for (final s in spans)
        '${s.kind == YearSpanKind.planned ? 'За графіком' : 'Фактично'}: '
            '${Fmt.date(s.from)}–${Fmt.date(s.to)}'
            '${s.label.isEmpty ? '' : ' (${s.label})'}'
            '${s.conflict ? ' — перетин' : ''}',
    ].join('\n');
    final strip = CustomPaint(
      painter: _YearStripPainter(
        year: year,
        spans: spans,
        // The roles of a chart: the grid, the planned line, the first series, a
        // conflict.
        grid: scheme.outlineVariant,
        planned: scheme.primary,
        actual: series.first,
        conflict: scheme.toneColor(StatusTone.error),
      ),
      child: const SizedBox.expand(),
    );
    return tooltip.isEmpty ? strip : Tooltip(message: tooltip, child: strip);
  }
}

/// Short month names for a header over a [YearStrip].
const yearStripMonths = [
  'січ',
  'лют',
  'бер',
  'кві',
  'тра',
  'чер',
  'лип',
  'сер',
  'вер',
  'жов',
  'лис',
  'гру',
];

/// The header «січ лют … гру» aligned with a [YearStrip] of the same width.
class YearStripHeader extends StatelessWidget {
  const YearStripHeader({super.key});

  @override
  Widget build(BuildContext context) => Row(
    children: [
      for (final m in yearStripMonths)
        Expanded(
          child: Text(
            m,
            textAlign: TextAlign.center,
            style: DsText.captionMuted(context),
          ),
        ),
    ],
  );
}

class _YearStripPainter extends CustomPainter {
  _YearStripPainter({
    required this.year,
    required this.spans,
    required this.grid,
    required this.planned,
    required this.actual,
    required this.conflict,
  });

  final int year;
  final List<YearSpan> spans;
  final Color grid;
  final Color planned;
  final Color actual;
  final Color conflict;

  @override
  void paint(Canvas canvas, Size size) {
    final start = DateTime.utc(year);
    final days = DateTime.utc(year + 1).difference(start).inDays;
    double x(DateTime d) =>
        (d.difference(start).inDays.clamp(0, days)) * size.width / days;
    final line = Paint()
      ..color = grid
      ..strokeWidth = 1;
    for (var m = 1; m < 12; m++) {
      final dx = x(DateTime.utc(year, m + 1));
      canvas.drawLine(Offset(dx, 0), Offset(dx, size.height), line);
    }
    final top = size.height * 0.2;
    final bottom = size.height * 0.8;
    for (final s in spans) {
      final from = DateTime.tryParse(s.from);
      final to = DateTime.tryParse(s.to);
      if (from == null || to == null) continue;
      final f = DateTime.utc(from.year, from.month, from.day);
      final t = DateTime.utc(to.year, to.month, to.day + 1);
      if (t.isBefore(start) || f.year > year) continue;
      final rect = Rect.fromLTRB(
        x(f),
        top,
        x(t).clamp(x(f) + 2, size.width),
        bottom,
      );
      final colour = s.conflict
          ? conflict
          : (s.kind == YearSpanKind.planned ? planned : actual);
      final paint = Paint()
        ..color = colour
        ..style = s.kind == YearSpanKind.planned
            ? PaintingStyle.stroke
            : PaintingStyle.fill
        ..strokeWidth = 1.5;
      canvas.drawRect(rect, paint);
    }
  }

  @override
  bool shouldRepaint(_YearStripPainter old) =>
      old.year != year ||
      old.spans != spans ||
      old.grid != grid ||
      old.planned != planned ||
      old.actual != actual ||
      old.conflict != conflict;
}
