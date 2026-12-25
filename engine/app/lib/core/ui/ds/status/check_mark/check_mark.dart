import 'package:material_ui/material_ui.dart';

import '../../brand/brand_outlines.dart';
import '../../tokens/ds_colors.dart';
import '../../tokens/ds_tokens.dart';
import '../status_style.dart';

/// The check mark of the logo: «checked, it agrees». It stands beside a posted
/// document, a closed month, a figure that matches, and nowhere else; it is never
/// put in a frame and never used for a choice (the brand book, «Головне
/// правило»).
///
/// It is the signature motion of the program: when [shown] turns true, the mark
/// is written from its left end to its right one ([DsDuration.check],
/// [DsMotion.check]), in answer to what the user did. A mark that was there when
/// the screen opened is simply there, unless [writes] asks for the motion at
/// once (the logo, the end of a long task). It keeps its place while it is not
/// shown, so nothing moves around it.
class CheckMark extends StatefulWidget {
  const CheckMark({
    super.key,
    this.size = DsStatus.icon,
    this.shown = true,
    this.writes = false,
    this.color,
    this.semanticLabel,
  });

  /// The side of its box; the mark is as high as the box.
  final double size;

  final bool shown;

  /// Whether a mark shown from the first frame is written too.
  final bool writes;

  /// `null` is the green of the check mark ([DsColors.check]).
  final Color? color;

  final String? semanticLabel;

  @override
  State<CheckMark> createState() => CheckMarkState();
}

class CheckMarkState extends State<CheckMark>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller = AnimationController(
    vsync: this,
    duration: DsDuration.check,
    value: widget.shown && !widget.writes ? 1 : 0,
  );
  late final Animation<double> _written = CurvedAnimation(
    parent: _controller,
    curve: DsMotion.check,
  );
  bool _started = false;

  /// How much of the mark is written, 0…1.
  double get written => _written.value;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) return;
    _started = true;
    if (widget.shown && widget.writes) _write();
  }

  @override
  void didUpdateWidget(CheckMark oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.shown == oldWidget.shown) return;
    if (widget.shown) {
      _write();
    } else {
      _controller.value = 0;
    }
  }

  void _write() {
    if (DsMotion.reduced(context)) {
      _controller.value = 1;
    } else {
      _controller.forward(from: 0);
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Semantics(
    label: widget.shown ? widget.semanticLabel : null,
    child: SizedBox.square(
      dimension: widget.size,
      child: CustomPaint(
        painter: CheckMarkPainter(
          _written,
          widget.color ?? DsColors.of(context).check,
        ),
      ),
    ),
  );
}

/// Paints the check mark in the middle of its box as far as it is [written].
class CheckMarkPainter extends CustomPainter {
  CheckMarkPainter(this.written, this.color) : super(repaint: written);

  final Animation<double> written;
  final Color color;

  static final _mark = BrandOutlines.pathOf(BrandOutlines.small);

  @override
  void paint(Canvas canvas, Size size) {
    if (written.value <= 0) return;
    const box = BrandOutlines.smallSize;
    final scale = size.height / box.height;
    canvas
      ..save()
      ..translate((size.width - box.width * scale) / 2, 0)
      ..scale(scale);
    if (written.value < 1) {
      canvas.clipRect(
        Rect.fromLTWH(0, 0, box.width * written.value, box.height),
      );
    }
    canvas
      ..drawPath(_mark, Paint()..color = color)
      ..restore();
  }

  @override
  bool shouldRepaint(CheckMarkPainter old) =>
      old.color != color || old.written != written;
}
