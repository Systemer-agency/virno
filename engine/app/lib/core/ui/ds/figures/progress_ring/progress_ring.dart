import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';

/// How much of a whole is done, as a ring: the closed months of a year. The
/// [child] in the middle says the figure («2 з 12»), so the ring itself is read
/// by nobody. It draws itself once when it appears and moves to a new share when
/// it changes ([DsDuration.draw]); with system animations off it stands at once.
class ProgressRing extends StatelessWidget {
  const ProgressRing({
    super.key,
    required this.done,
    required this.total,
    required this.child,
    this.size = defaultSize,
    this.color,
  });

  /// [done] parts of [total]; an empty whole draws an empty ring.
  final int done;
  final int total;
  final Widget child;
  final double size;

  /// The colour of the done part; `null` is the primary colour.
  final Color? color;

  static const double defaultSize = 76;

  /// The width of the line.
  static const double weight = 7;

  /// The share that is done, 0…1.
  double get share => total <= 0 ? 0 : (done / total).clamp(0, 1).toDouble();

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return TweenAnimationBuilder<double>(
      tween: Tween(begin: DsMotion.reduced(context) ? share : 0, end: share),
      duration: DsMotion.of(context, DsDuration.draw),
      curve: DsMotion.standard,
      builder: (context, value, child) => CustomPaint(
        painter: RingPainter(
          share: value,
          color: color ?? scheme.primary,
          track: scheme.surfaceContainerHighest,
        ),
        child: child,
      ),
      child: SizedBox.square(
        dimension: size,
        child: Padding(
          padding: const EdgeInsets.all(weight + DsSpace.xs),
          child: Center(child: FittedBox(child: child)),
        ),
      ),
    );
  }
}

/// Draws [ProgressRing]: the track and the [share] of it that is done.
class RingPainter extends CustomPainter {
  RingPainter({required this.share, required this.color, required this.track});

  final double share;
  final Color color;
  final Color track;

  @override
  void paint(Canvas canvas, Size size) {
    final ring = (Offset.zero & size).deflate(ProgressRing.weight / 2);
    final line = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = ProgressRing.weight
      ..strokeCap = StrokeCap.round;
    canvas.drawOval(ring, line..color = track);
    if (share <= 0) return;
    canvas.drawArc(
      ring,
      -math.pi / 2,
      2 * math.pi * share,
      false,
      line..color = color,
    );
  }

  @override
  bool shouldRepaint(RingPainter old) =>
      old.share != share || old.color != color || old.track != track;
}
