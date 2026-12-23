import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `MarkedImage`, a screenshot with its marks; a drag draws on it.
class MarkedImageHarness extends Harness {
  MarkedImageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<MarkedImageHarness>(
    'знімок з позначками',
    _isImage,
    MarkedImageHarness.new,
  );

  static bool _isImage(Widget w) => w is MarkedImage;

  MarkedImage get _widget {
    final e = element;
    if (e.widget case final MarkedImage w) return w;
    for (final d in descendantsOf(e)) {
      if (d.widget case final MarkedImage w) return w;
    }
    throw HarnessFailure('$description: це не MarkedImage.');
  }

  /// The marks shown, in pixels of the picture.
  List<ScreenshotMark> get marks => _widget.marks;

  /// Whether a drag draws.
  bool get isDrawable => _widget.isDrawable;

  /// The picture size in pixels.
  Size get pixelSize => pngPixelSize(_widget.png)!;

  /// Where the picture is on screen (the space around it is not part of the
  /// picture).
  Rect get pictureRect {
    for (final d in descendantsOf(element)) {
      if (d.widget is AspectRatio) {
        return tester.getRect(elementFinder(d, description));
      }
    }
    throw HarnessFailure('$description: немає картинки.');
  }

  /// Screen pixels per pixel of the picture.
  double get scale => pictureRect.width / pixelSize.width;

  /// The screen point that shows [picture], a point in picture pixels.
  Offset toScreen(Offset picture) => pictureRect.topLeft + picture * scale;

  /// A drag with the mouse on the screen from [from] to [to] (screen
  /// points), in a few moves, as a hand draws.
  Future<void> dragOnScreen(Offset from, Offset to) async {
    final mouse = await tester.startGesture(
      from,
      kind: PointerDeviceKind.mouse,
    );
    await tester.pump();
    for (var i = 1; i <= 4; i++) {
      await mouse.moveTo(Offset.lerp(from, to, i / 4)!);
      await tester.pump();
    }
    await mouse.up();
    await settle();
  }

  /// Draws from [from] to [to], both in pixels of the picture.
  Future<void> draw(Offset from, Offset to) =>
      dragOnScreen(toScreen(from), toScreen(to));
}
