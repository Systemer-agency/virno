import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/helper/helper_avatar/helper_avatar.dart';

import '../../../harness_core/harness.dart';

/// `HelperAvatar`: the face of the helper.
class HelperAvatarHarness extends Harness {
  HelperAvatarHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<HelperAvatarHarness>(
    'аватар помічника',
    _isAvatar,
    HelperAvatarHarness.new,
  );

  static bool _isAvatar(Widget w) => w is HelperAvatar;

  AvatarMood get mood => widgetAs<HelperAvatar>().mood;

  AvatarPainter get _painter =>
      descendantsOf(element)
              .map((e) => e.renderObject)
              .whereType<RenderCustomPaint>()
              .first
              .painter!
          as AvatarPainter;

  /// How light the sheet and the face on it are, from 0 to 1.
  double get sheetLight => _painter.sheet.computeLuminance();
  double get faceLight => _painter.ink.computeLuminance();

  /// Remembers the drawing as it is now; the function says whether it has
  /// changed since.
  bool Function() watchDrawing() {
    final before = _painter;
    return () => _painter.shouldRepaint(before);
  }

  /// Whether the avatar asks for another frame, with nothing else on the
  /// screen that moves.
  bool get isMoving => tester.binding.hasScheduledFrame;
}
