import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `MatchText`, a text with the parts a search found highlighted. The
/// harness reads the painted paragraph: the text and the highlighted parts as
/// the user sees them.
class MatchTextHarness extends Harness {
  MatchTextHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<MatchTextHarness>(
    'текст зі знайденим',
    _isMatchText,
    MatchTextHarness.new,
  );

  static bool _isMatchText(Widget w) => w is MatchText;

  RenderParagraph get _paragraph {
    for (final d in descendantsOf(element)) {
      final r = d.renderObject;
      if (d.widget is RichText && r is RenderParagraph) return r;
    }
    throw StateError('$description: no paragraph');
  }

  /// The whole text as painted.
  @override
  String get text => _paragraph.text.toPlainText();

  /// The highlighted parts, in their order.
  List<String> get marked => [
    for (final s in _spans(_paragraph.text))
      if (s.style?.backgroundColor != null) s.text ?? '',
  ];

  /// The style of the highlighted parts; `null` if nothing is highlighted.
  TextStyle? get markStyle {
    for (final s in _spans(_paragraph.text)) {
      if (s.style?.backgroundColor != null) return s.style;
    }
    return null;
  }

  /// Whether the text is cut with «…».
  bool get isCut => _paragraph.didExceedMaxLines;

  static Iterable<TextSpan> _spans(InlineSpan span) sync* {
    if (span is! TextSpan) return;
    yield span;
    for (final c in span.children ?? const <InlineSpan>[]) {
      yield* _spans(c);
    }
  }
}
