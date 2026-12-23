import 'package:material_ui/material_ui.dart';

import '../../grid/grid_style.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';

/// The steady «changed here, not saved yet» mark over a field ([marked]): a
/// ring in the accent colour of the theme and a light fill of the same accent.
/// It uses the colour of a row's «just changed» mark ([GridStyle.markColor] at
/// [level]) but stays while [marked] is true instead of fading. The fields a
/// module filled in an open form keep it until the document is saved; a table
/// part cell has the same fill (`GridCellMarks.assisted`).
///
/// It appears with [DsDuration.highlightIn] ([DsMotion.enter]) and disappears
/// with [DsDuration.highlightFade] ([DsMotion.standard]), or immediately with
/// system animations off. It is painted over [child] and takes no part in
/// layout, hit testing or semantics. The widget tree has the same shape with
/// and without the mark, so the field keeps its element, its state and the
/// keyboard.
class DsChangedMark extends StatefulWidget {
  const DsChangedMark({super.key, required this.marked, required this.child});

  final bool marked;
  final Widget child;

  /// The strength of the steady mark on the scale of the «just changed» mark
  /// ([GridStyle.markColor]): half of its peak, so the text under it stays
  /// readable for as long as the mark lasts.
  static const double level = 0.5;

  @override
  State<DsChangedMark> createState() => DsChangedMarkState();
}

class DsChangedMarkState extends State<DsChangedMark>
    with SingleTickerProviderStateMixin {
  /// Created when the field is first marked: a form wraps every field, and most
  /// are never marked.
  AnimationController? _controller;
  CurvedAnimation? _strength;

  /// The current strength of the mark: at 0 nothing is drawn, at 1 the mark is
  /// held.
  double get strength => _strength?.value ?? 0;

  CurvedAnimation _made(double value) {
    final controller = _controller = AnimationController(
      vsync: this,
      duration: DsDuration.highlightIn,
      reverseDuration: DsDuration.highlightFade,
      value: value,
    );
    return _strength = CurvedAnimation(
      parent: controller,
      curve: DsMotion.enter,
      reverseCurve: DsMotion.standard,
    );
  }

  @override
  void initState() {
    super.initState();
    if (widget.marked) _made(1);
  }

  @override
  void didUpdateWidget(DsChangedMark oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.marked == oldWidget.marked) return;
    if (_controller == null) _made(0);
    final controller = _controller!;
    if (DsMotion.reduced(context)) {
      controller.value = widget.marked ? 1 : 0;
    } else if (widget.marked) {
      controller.forward();
    } else {
      controller.reverse();
    }
  }

  @override
  void dispose() {
    _strength?.dispose();
    _controller?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final strength = _strength;
    final style = GridStyle.of(context);
    // The widget tree keeps the same shape with and without the mark.
    return CustomPaint(
      foregroundPainter: strength == null
          ? null
          : _MarkPainter(
              strength: strength,
              ring: style.scheme.primary,
              fill: style.markColor(DsChangedMark.level),
              radius: DsShape.of(context).radiusControl,
            ),
      child: widget.child,
    );
  }
}

class _MarkPainter extends CustomPainter {
  _MarkPainter({
    required this.strength,
    required this.ring,
    required this.fill,
    required this.radius,
  }) : super(repaint: strength);

  final Animation<double> strength;
  final Color ring;
  final Color fill;
  final double radius;

  /// Clear of the field's own border, like the error flash.
  static const double _outset = DsSpace.xxs;

  /// The width of the ring: thinner than the flash, because this ring stays.
  static const double _width = 1.5;

  @override
  void paint(Canvas canvas, Size size) {
    final s = strength.value;
    if (s <= 0) return;
    final rect = RRect.fromRectAndRadius(
      (Offset.zero & size).inflate(_outset),
      Radius.circular(radius + _outset),
    );
    canvas.drawRRect(rect, Paint()..color = fill.withValues(alpha: fill.a * s));
    canvas.drawRRect(
      rect,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = _width
        ..color = ring.withValues(alpha: ring.a * s),
    );
  }

  @override
  bool shouldRepaint(_MarkPainter old) =>
      old.strength != strength ||
      old.ring != ring ||
      old.fill != fill ||
      old.radius != radius;
}
