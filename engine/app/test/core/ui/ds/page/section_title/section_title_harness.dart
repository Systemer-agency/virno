import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `SectionTitle`: the title of a section, card or panel.
class SectionTitleHarness extends Harness {
  SectionTitleHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SectionTitleHarness>(
    'заголовок розділу',
    _isTitle,
    SectionTitleHarness.new,
  );

  static bool _isTitle(Widget w) => w is SectionTitle;

  @override
  String get text => widgetAs<SectionTitle>().text;
  bool get isMinor => widgetAs<SectionTitle>().minor;

  /// The style of the title text as painted.
  TextStyle? get style {
    for (final d in descendantsOf(element)) {
      final w = d.widget;
      if (w is Text && w.data == text) return w.style;
    }
    return null;
  }

  RenderParagraph? get _paragraph {
    for (final d in descendantsOf(element)) {
      final r = d.renderObject;
      if (d.widget is RichText && r is RenderParagraph) {
        if (r.text.toPlainText() == text) return r;
      }
    }
    return null;
  }

  /// Whether the title is cut with «…»: more text than its lines hold.
  bool get isCut => _paragraph?.didExceedMaxLines ?? false;

  /// The height of the title text as laid out (one line or several).
  double get textHeight => _paragraph?.size.height ?? 0;
}
