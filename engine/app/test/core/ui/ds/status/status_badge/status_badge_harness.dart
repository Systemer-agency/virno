import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `StatusBadge` (and `DocStatusBadge` built on it).
class StatusBadgeHarness extends Harness {
  StatusBadgeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<StatusBadgeHarness>(
    'позначка статусу',
    _isBadge,
    StatusBadgeHarness.new,
  );

  static bool _isBadge(Widget w) => w is StatusBadge;

  StatusBadge get _badge => widgetAs<StatusBadge>();

  StatusTone get tone => _badge.tone;
  String get label => _badge.label;
  bool get isIconOnly => _badge.iconOnly;

  /// The lines its label may take before it is cut.
  int get maxLines => _badge.maxLines;

  /// The label is cut (`…`) by the width it has.
  bool get labelCut => [element, ...descendantsOf(element)].any(
    (e) =>
        e.renderObject is RenderParagraph &&
        (e.renderObject! as RenderParagraph).didExceedMaxLines,
  );
  IconData get icon => _badge.icon;

  /// Its picture: the check mark or the icon of the state.
  StatusGlyphHarness get glyph => first(StatusGlyphHarness.kind);

  /// The colour of its picture: that of the tone, the green of the check mark
  /// for «done».
  Color? get color => glyph.check?.color ?? glyph.icon?.color;
}
