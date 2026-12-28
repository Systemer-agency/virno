import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/helper/helper_avatar/avatar_face.dart';
import 'package:oblik/features/helper/helper_avatar/avatar_painter.dart';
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

  /// The dot beside the face.
  AvatarSign? get sign => widgetAs<HelperAvatar>().sign;

  AvatarPainter get _painter =>
      descendantsOf(element)
              .map((e) => e.renderObject)
              .whereType<RenderCustomPaint>()
              .first
              .painter!
          as AvatarPainter;

  /// The face as it is drawn now.
  AvatarFace get face => _painter.face;

  /// How light the ring round the picture is, from 0 to 1.
  double get ringLight => _painter.ring.computeLuminance();

  /// Whether the avatar asks for another frame, with nothing else on the
  /// screen that moves.
  bool get isMoving => tester.binding.hasScheduledFrame;

  /// The faces of the next [time], one every 50 ms.
  Future<List<AvatarFace>> watch(Duration time) async {
    const step = Duration(milliseconds: 50);
    final faces = <AvatarFace>[];
    for (var t = Duration.zero; t < time; t += step) {
      await pump(step);
      faces.add(face);
    }
    return faces;
  }
}
