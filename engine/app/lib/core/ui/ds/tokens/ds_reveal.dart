import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

import 'ds_tokens.dart';

// Drawing the eye to a place in a form (the field of an error after «Провести»,
// the banner of an error without a field): the smooth scroll to it is here, the
// flash over it is `DsAttentionFlash`. The motion is smooth, not fast, never
// delays the next key, and with system animations off everything is in place
// immediately ([DsMotion.of]).

/// Whether [context] is wholly visible in the nearest enclosing scroll view
/// (`true` if there is none: nothing to bring into view).
bool isWhollyInView(BuildContext context) {
  final box = context.findRenderObject();
  final position = Scrollable.maybeOf(context)?.position;
  if (box == null || !box.attached || position == null) return true;
  final viewport = RenderAbstractViewport.maybeOf(box);
  if (viewport == null || !position.hasContentDimensions) return true;
  // The offsets that put the top of the place at the top of the viewport and
  // its bottom at the bottom: between them it is wholly in view.
  final top = viewport.getOffsetToReveal(box, 0).offset;
  final bottom = viewport.getOffsetToReveal(box, 1).offset;
  return bottom <= top && position.pixels >= bottom && position.pixels <= top;
}

/// Smoothly brings [context] into view of the enclosing scroll views
/// ([DsDuration.scroll], [DsMotion.standard]), to [alignment] of the viewport
/// (0.5 is the middle), if any part of it is out of view; a place already
/// wholly visible does not move the form. With system animations off the form
/// jumps there.
Future<void> revealSmoothly(BuildContext context, {double alignment = 0.5}) {
  if (isWhollyInView(context)) return Future<void>.value();
  return Scrollable.ensureVisible(
    context,
    alignment: alignment,
    duration: DsMotion.of(context, DsDuration.scroll),
    curve: DsMotion.standard,
  );
}
