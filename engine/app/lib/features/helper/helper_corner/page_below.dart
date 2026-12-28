import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// What lies over the page and can look at the buttons under it
/// ([RenderPageBelow.controlAt]).
class PageBelow extends SingleChildRenderObjectWidget {
  const PageBelow({super.key, required Widget super.child});

  @override
  RenderPageBelow createRenderObject(BuildContext context) => RenderPageBelow();
}

class RenderPageBelow extends RenderProxyBox {
  bool _looking = false;

  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) =>
      !_looking && super.hitTest(result, position: position);

  /// The place in this box of the button, the link or the switch of the page
  /// that a press at [position] would reach if nothing lay over it; `null` if
  /// there is none, or one that cannot be pressed now.
  Rect? controlAt(Offset position) {
    var over = parent;
    while (over != null && over is! RenderStack) {
      over = over.parent;
    }
    if (over is! RenderStack) return null;
    final hits = BoxHitTestResult();
    _looking = true;
    try {
      over.hitTest(hits, position: localToGlobal(position, ancestor: over));
    } finally {
      _looking = false;
    }
    for (final hit in hits.path) {
      final box = hit.target;
      if (box is! RenderSemanticsAnnotations) continue;
      final says = box.properties;
      final control =
          (says.button ?? false) ||
          (says.link ?? false) ||
          says.checked != null ||
          says.toggled != null;
      if (!control) continue;
      if (says.enabled == false) return null;
      return MatrixUtils.transformRect(
        box.getTransformTo(over),
        Offset.zero & box.size,
      ).shift(-localToGlobal(Offset.zero, ancestor: over));
    }
    return null;
  }
}
