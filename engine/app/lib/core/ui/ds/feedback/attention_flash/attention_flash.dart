import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tone.dart';
import '../../tokens/ds_tokens.dart';

/// A short flash over [child] that draws the eye to it: a ring in the colour of
/// [tone] around it and a light fill of the tone's container colour under the
/// ring. It is held while a scroll brings the target into view, then fades out
/// ([DsDuration.highlightIn], [DsDuration.highlightHold],
/// [DsDuration.highlightFade]). Used for the error field that a form jumps to
/// (`FormBuilderState.showError`) and for the banner of an error without a
/// field.
///
/// Each new value of [pulse] above zero plays the flash once from the start;
/// the first build and an unchanged [pulse] show nothing. The flash is painted
/// over [child] and takes no part in layout, hit testing or semantics: what is
/// under it stays unchanged, and the keyboard and pointer act on it
/// immediately. With system animations off (`MediaQuery.disableAnimations`)
/// there is no flash: the focus and the red field show where the error is.
class DsAttentionFlash extends StatefulWidget {
  const DsAttentionFlash({
    super.key,
    required this.pulse,
    required this.child,
    this.tone = StatusTone.error,
  });

  /// The number of flashes requested: each new value plays one.
  final int pulse;
  final StatusTone tone;
  final Widget child;

  @override
  State<DsAttentionFlash> createState() => DsAttentionFlashState();
}

class DsAttentionFlashState extends State<DsAttentionFlash>
    with SingleTickerProviderStateMixin {
  /// Made on the first flash: a form has a holder per field, and most
  /// never flash.
  AnimationController? _controller;

  /// The whole flash: it appears, holds while the scroll brings the target into
  /// view ([DsDuration.scroll] is shorter than the hold) and fades out.
  static final _whole =
      DsDuration.highlightIn +
      DsDuration.highlightHold +
      DsDuration.highlightFade;

  /// The strength of the flash, 0…1, over the three phases defined by the
  /// tokens.
  late final Animation<double> _strength = TweenSequence<double>([
    TweenSequenceItem(
      tween: Tween<double>(
        begin: 0,
        end: 1,
      ).chain(CurveTween(curve: DsMotion.standard)),
      weight: DsDuration.highlightIn.inMilliseconds.toDouble(),
    ),
    TweenSequenceItem(
      tween: ConstantTween(1),
      weight: DsDuration.highlightHold.inMilliseconds.toDouble(),
    ),
    TweenSequenceItem(
      tween: Tween<double>(
        begin: 1,
        end: 0,
      ).chain(CurveTween(curve: DsMotion.standard)),
      weight: DsDuration.highlightFade.inMilliseconds.toDouble(),
    ),
  ]).animate(_controller!);

  /// The current strength of the flash: at 0 nothing is drawn, at 1 the ring is
  /// at full strength.
  double get strength => _controller == null ? 0 : _strength.value;

  @override
  void didUpdateWidget(DsAttentionFlash oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.pulse == oldWidget.pulse || widget.pulse <= 0) return;
    if (DsMotion.reduced(context)) {
      _controller?.value = 0;
      return;
    }
    (_controller ??= AnimationController(
      vsync: this,
      duration: _whole,
    )).forward(from: 0);
  }

  @override
  void dispose() {
    _controller?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final controller = _controller;
    final scheme = Theme.of(context).colorScheme;
    // One shape before and after the first flash: the child keeps its
    // element, its state and the keyboard.
    return CustomPaint(
      foregroundPainter: controller == null
          ? null
          : _FlashPainter(
              strength: _strength,
              ring: scheme.toneColor(widget.tone),
              fill: scheme.toneContainer(widget.tone),
              radius: DsShape.of(context).radiusControl,
            ),
      child: widget.child,
    );
  }
}

/// The ring and the fill of [DsAttentionFlash], at [strength].
class _FlashPainter extends CustomPainter {
  _FlashPainter({
    required this.strength,
    required this.ring,
    required this.fill,
    required this.radius,
  }) : super(repaint: strength);

  final Animation<double> strength;
  final Color ring;
  final Color fill;
  final double radius;

  /// How far the ring extends beyond the target, to stay clear of the field's
  /// own border.
  static const double _outset = DsSpace.xxs;

  /// The width of the ring.
  static const double _width = 2;

  /// The opacity of the fill at full strength: the text under it stays
  /// readable.
  static const double _fillOpacity = 0.35;

  @override
  void paint(Canvas canvas, Size size) {
    final s = strength.value;
    if (s <= 0) return;
    final rect = RRect.fromRectAndRadius(
      (Offset.zero & size).inflate(_outset),
      Radius.circular(radius + _outset),
    );
    canvas.drawRRect(
      rect,
      Paint()..color = fill.withValues(alpha: fill.a * _fillOpacity * s),
    );
    canvas.drawRRect(
      rect,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = _width
        ..color = ring.withValues(alpha: ring.a * s),
    );
  }

  @override
  bool shouldRepaint(_FlashPainter old) =>
      old.strength != strength ||
      old.ring != ring ||
      old.fill != fill ||
      old.radius != radius;
}
