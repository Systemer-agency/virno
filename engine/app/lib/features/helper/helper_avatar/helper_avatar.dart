import 'dart:math' as math;
import 'dart:ui' show lerpDouble;

import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';

/// What the face of the helper says.
enum AvatarMood {
  /// Waits for a question.
  calm,

  /// The person is writing: it looks down at the field.
  listening,

  /// Works on an answer: its eyes go along the lines.
  thinking,

  /// The answer is there.
  pleased,

  /// Something went wrong: a refusal of the program or no answer.
  concerned,
}

/// The helper: a sheet of a ledger with a folded corner and a face.
///
/// It is a picture for the eyes only; what it does is always said in words
/// beside it, so a screen reader passes it by. It moves when its [mood] changes
/// and while it is [AvatarMood.thinking], and not at all with «less motion» or
/// when it is [still] (the button on the top bar).
class HelperAvatar extends StatefulWidget {
  const HelperAvatar({
    super.key,
    required this.size,
    this.mood = AvatarMood.calm,
    this.still = false,
  });

  final double size;
  final AvatarMood mood;

  /// Shows the [mood] without any motion.
  final bool still;

  @override
  State<HelperAvatar> createState() => _HelperAvatarState();
}

class _HelperAvatarState extends State<HelperAvatar>
    with TickerProviderStateMixin {
  late final AnimationController _change;
  late final AnimationController _blink;
  late final AnimationController _reading;
  late AvatarFace _from = AvatarFace.of(widget.mood);
  late AvatarFace _to = _from;

  AvatarFace get _face =>
      AvatarFace.lerp(_from, _to, DsMotion.standard.transform(_change.value));

  @override
  void initState() {
    super.initState();
    _change = AnimationController(
      vsync: this,
      duration: DsDuration.avatarMood,
      value: 1,
    );
    _blink = AnimationController(vsync: this, duration: DsDuration.avatarBlink);
    _reading = AnimationController(
      vsync: this,
      duration: DsDuration.avatarLine,
    );
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _read();
  }

  @override
  void didUpdateWidget(HelperAvatar old) {
    super.didUpdateWidget(old);
    if (old.mood != widget.mood) {
      _from = _face;
      _to = AvatarFace.of(widget.mood);
      if (_moves) {
        _change.forward(from: 0);
        _blink.forward(from: 0);
      } else {
        _change.value = 1;
        _blink.value = 0;
      }
    }
    _read();
  }

  @override
  void dispose() {
    _change.dispose();
    _blink.dispose();
    _reading.dispose();
    super.dispose();
  }

  bool get _moves => !widget.still && !DsMotion.reduced(context);

  void _read() {
    final reads = _moves && widget.mood == AvatarMood.thinking;
    if (reads && !_reading.isAnimating) {
      _reading.repeat();
    } else if (!reads && _reading.isAnimating) {
      _reading
        ..stop()
        ..value = 0;
    }
  }

  /// The sheet is as dark or as light as the icons around it: ink on paper, and
  /// paper on the ink of the top bar.
  static (Color sheet, Color ink) _colorsOf(BuildContext context) {
    final colors = DsColors.of(context);
    final icons = IconTheme.of(context).color?.computeLuminance();
    if (icons == null) return (colors.aiMark, colors.onAiMark);
    double from(Color c) => (c.computeLuminance() - icons).abs();
    return from(colors.onAiMark) < from(colors.aiMark)
        ? (colors.onAiMark, colors.aiMark)
        : (colors.aiMark, colors.onAiMark);
  }

  @override
  Widget build(BuildContext context) {
    final (sheet, ink) = _colorsOf(context);
    return ExcludeSemantics(
      child: RepaintBoundary(
        child: AnimatedBuilder(
          animation: Listenable.merge([_change, _blink, _reading]),
          builder: (context, _) => CustomPaint(
            size: Size.square(widget.size),
            painter: AvatarPainter(
              face: _face.moved(blink: _blink.value, line: _reading.value),
              sheet: sheet,
              ink: ink,
            ),
          ),
        ),
      ),
    );
  }
}

/// The face in numbers: what moves between the moods.
@immutable
final class AvatarFace {
  const AvatarFace({
    this.lookX = 0,
    this.lookY = 0,
    this.eyes = 1,
    this.smile = 0,
    this.mouth = 1,
    this.brows = 0,
  });

  factory AvatarFace.of(AvatarMood mood) => switch (mood) {
    AvatarMood.calm => const AvatarFace(smile: 0.6),
    AvatarMood.listening => const AvatarFace(lookY: 1, eyes: 1.1, smile: 0.4),
    AvatarMood.thinking => const AvatarFace(lookX: -1, lookY: 0.4, mouth: 0.5),
    AvatarMood.pleased => const AvatarFace(eyes: 0.85, smile: 1, mouth: 1.15),
    AvatarMood.concerned => const AvatarFace(
      lookY: 0.4,
      eyes: 0.8,
      smile: -0.5,
      mouth: 0.8,
      brows: 1,
    ),
  };

  /// Where it looks: from -1 (left, up) to 1 (right, down).
  final double lookX;
  final double lookY;

  /// How open the eyes are.
  final double eyes;

  /// The bend of the mouth: 1 is a smile, -1 its opposite.
  final double smile;

  /// The width of the mouth.
  final double mouth;

  /// How far the brows are drawn together; at 0 there are none.
  final double brows;

  static AvatarFace lerp(AvatarFace a, AvatarFace b, double t) => AvatarFace(
    lookX: lerpDouble(a.lookX, b.lookX, t)!,
    lookY: lerpDouble(a.lookY, b.lookY, t)!,
    eyes: lerpDouble(a.eyes, b.eyes, t)!,
    smile: lerpDouble(a.smile, b.smile, t)!,
    mouth: lerpDouble(a.mouth, b.mouth, t)!,
    brows: lerpDouble(a.brows, b.brows, t)!,
  );

  /// The face at a moment of its motions, both from 0 to 1: [blink] closes the
  /// eyes and opens them, [line] takes them along a line slowly and back fast.
  AvatarFace moved({required double blink, required double line}) {
    const back = 0.8;
    final along = line < back ? line / back : (1 - line) / (1 - back);
    return AvatarFace(
      lookX: lookX + 2 * along,
      lookY: lookY,
      eyes: eyes * (1 - math.sin(math.pi * blink)),
      smile: smile,
      mouth: mouth,
      brows: brows,
    );
  }

  @override
  bool operator ==(Object other) =>
      other is AvatarFace &&
      other.lookX == lookX &&
      other.lookY == lookY &&
      other.eyes == eyes &&
      other.smile == smile &&
      other.mouth == mouth &&
      other.brows == brows;

  @override
  int get hashCode => Object.hash(lookX, lookY, eyes, smile, mouth, brows);
}

/// The drawing on the grid of 24 units of the program's icons, with flat ends
/// of the lines as in the logo.
class AvatarPainter extends CustomPainter {
  const AvatarPainter({
    required this.face,
    required this.sheet,
    required this.ink,
  });

  final AvatarFace face;
  final Color sheet;
  final Color ink;

  static const _grid = 24.0;
  static const _line = 2.25;
  static const _fold = 6.0;

  /// The other corners are eased, as those of the tiles of the page.
  static const _corner = 3.0;
  static const _eased = Radius.circular(_corner);

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / _grid);
    final fill = Paint()..color = sheet;
    // The sheet without its corner, and the corner folded over it.
    canvas
      ..drawPath(
        Path()
          ..moveTo(3, 1 + _corner)
          ..arcToPoint(const Offset(3 + _corner, 1), radius: _eased)
          ..lineTo(21 - _fold, 1)
          ..lineTo(21, 1 + _fold)
          ..lineTo(21, 23 - _corner)
          ..arcToPoint(const Offset(21 - _corner, 23), radius: _eased)
          ..lineTo(3 + _corner, 23)
          ..arcToPoint(const Offset(3, 23 - _corner), radius: _eased)
          ..close(),
        fill,
      )
      ..drawPath(
        Path()
          ..moveTo(21 - _fold, 1)
          ..lineTo(21 - _fold, 1 + _fold)
          ..lineTo(21, 1 + _fold),
        Paint()
          ..color = ink
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1,
      );

    final line = Paint()
      ..color = ink
      ..style = PaintingStyle.stroke
      ..strokeWidth = _line;
    final look = Offset(face.lookX * 1.5, face.lookY);
    for (final x in const [8.75, 15.25]) {
      final eye = Offset(x, 12) + look;
      final half = math.max(2.1 * face.eyes, 0.5);
      canvas.drawLine(eye.translate(0, -half), eye.translate(0, half), line);
      if (face.brows > 0) {
        // Raised towards the middle: worried, not angry.
        final inner = x < _grid / 2 ? 1.0 : -1.0;
        canvas.drawLine(
          eye.translate(-1.9 * inner, -3.2),
          eye.translate(1.9 * inner, -3.2 - 1.3 * face.brows),
          Paint()
            ..color = ink.withValues(alpha: face.brows)
            ..style = PaintingStyle.stroke
            ..strokeWidth = 1.5,
        );
      }
    }
    final half = 3.25 * face.mouth;
    final mouth = Offset(_grid / 2 + look.dx * 0.5, 17.75);
    canvas.drawPath(
      Path()
        ..moveTo(mouth.dx - half, mouth.dy)
        ..quadraticBezierTo(
          mouth.dx,
          mouth.dy + 3.6 * face.smile,
          mouth.dx + half,
          mouth.dy,
        ),
      line..strokeWidth = 1.75,
    );
  }

  @override
  bool shouldRepaint(AvatarPainter old) =>
      old.face != face || old.sheet != sheet || old.ink != ink;
}
