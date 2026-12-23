import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';

import '../markup_style.dart';
import '../screenshot_marks.dart';

/// A screenshot (PNG) with its marks, as large as the space allows while
/// keeping the proportions of the picture, placed by [alignment]. The marks are
/// in pixels of the picture and are painted by the same function that burns
/// them into the PNG ([burnMarks]). The line is never thinner than
/// [DsMarkup.minScreenStroke] on screen, so a mark stays visible on a small
/// preview.
///
/// With [tool] and [onMark] the user can draw on the picture: a drag with the
/// mouse or the touchpad draws a [tool] from the press point to the release
/// point, shown while dragging. A drag shorter than [DsMarkup.minDrag] is a
/// click and draws nothing. [onMark] gets the mark in pixels of the picture,
/// clamped to its edges.
class MarkedImage extends StatefulWidget {
  const MarkedImage({
    super.key,
    required this.png,
    this.marks = const [],
    this.tool,
    this.onMark,
    this.alignment = Alignment.center,
    this.semanticLabel = 'Знімок екрана',
  });

  final Uint8List png;
  final List<ScreenshotMark> marks;

  /// What a drag draws; `null` if the picture is only shown.
  final MarkTool? tool;
  final ValueChanged<ScreenshotMark>? onMark;
  final AlignmentGeometry alignment;
  final String semanticLabel;

  /// Whether a drag draws a mark.
  bool get isDrawable => tool != null && onMark != null;

  /// The line on the screen (logical pixels) of a picture of [pixels]
  /// shown at [scale]: the line of the PNG scaled, but at least
  /// [DsMarkup.minScreenStroke].
  static double screenStrokeOf(Size pixels, double scale) =>
      math.max(DsMarkup.strokeOf(pixels) * scale, DsMarkup.minScreenStroke);

  @override
  State<MarkedImage> createState() => _MarkedImageState();
}

class _MarkedImageState extends State<MarkedImage> {
  late Size? _pixels = pngPixelSize(widget.png);

  /// The mark being drawn.
  ScreenshotMark? _draft;

  @override
  void didUpdateWidget(MarkedImage old) {
    super.didUpdateWidget(old);
    if (!identical(old.png, widget.png)) _pixels = pngPixelSize(widget.png);
    if (!widget.isDrawable) _draft = null;
  }

  @override
  Widget build(BuildContext context) {
    final pixels = _pixels;
    final label = widget.marks.isEmpty
        ? widget.semanticLabel
        : '${widget.semanticLabel}, позначок: ${widget.marks.length}';
    if (pixels == null) {
      // Not a PNG we can measure: the picture alone, without marks.
      return Image.memory(
        widget.png,
        fit: BoxFit.contain,
        alignment: widget.alignment,
        gaplessPlayback: true,
        semanticLabel: label,
      );
    }
    return Align(
      alignment: widget.alignment,
      widthFactor: 1,
      heightFactor: 1,
      child: AspectRatio(
        aspectRatio: pixels.width / pixels.height,
        child: LayoutBuilder(
          builder: (context, box) {
            final scale = box.maxWidth / pixels.width;
            final screenStroke = MarkedImage.screenStrokeOf(pixels, scale);
            Widget picture = CustomPaint(
              foregroundPainter: _MarksPainter(
                marks: [...widget.marks, ?_draft],
                scale: scale,
                stroke: screenStroke / scale,
              ),
              child: SizedBox.expand(
                child: Image.memory(
                  widget.png,
                  fit: BoxFit.fill,
                  gaplessPlayback: true,
                  semanticLabel: label,
                ),
              ),
            );
            if (widget.isDrawable) {
              picture = MouseRegion(
                cursor: SystemMouseCursors.precise,
                child: GestureDetector(
                  dragStartBehavior: DragStartBehavior.down,
                  onPanStart: (d) => _start(_toPicture(d.localPosition, scale)),
                  onPanUpdate: (d) =>
                      _update(_toPicture(d.localPosition, scale)),
                  onPanEnd: (_) => _end(scale),
                  onPanCancel: () => setState(() => _draft = null),
                  child: picture,
                ),
              );
            }
            return picture;
          },
        ),
      ),
    );
  }

  /// Converts a point of the box to pixels of the picture, kept inside its
  /// edges.
  Offset _toPicture(Offset local, double scale) {
    final pixels = _pixels!;
    final p = local / scale;
    return Offset(
      p.dx.clamp(0, pixels.width).toDouble(),
      p.dy.clamp(0, pixels.height).toDouble(),
    );
  }

  void _start(Offset at) {
    final tool = widget.tool;
    if (tool == null) return;
    setState(() => _draft = ScreenshotMark(tool, at, at));
  }

  void _update(Offset at) {
    final d = _draft;
    if (d == null) return;
    setState(() => _draft = ScreenshotMark(d.tool, d.from, at));
  }

  void _end(double scale) {
    final d = _draft;
    setState(() => _draft = null);
    if (d == null) return;
    if ((d.to - d.from).distance * scale < DsMarkup.minDrag) return;
    widget.onMark?.call(d);
  }
}

class _MarksPainter extends CustomPainter {
  _MarksPainter({
    required this.marks,
    required this.scale,
    required this.stroke,
  });

  final List<ScreenshotMark> marks;
  final double scale;

  /// The line in pixels of the picture.
  final double stroke;

  @override
  void paint(Canvas canvas, Size size) {
    if (marks.isEmpty) return;
    canvas
      ..save()
      ..clipRect(Offset.zero & size)
      ..scale(scale);
    paintMarks(canvas, marks, stroke);
    canvas.restore();
  }

  @override
  bool shouldRepaint(_MarksPainter old) =>
      old.scale != scale ||
      old.stroke != stroke ||
      !listEquals(old.marks, marks);
}
