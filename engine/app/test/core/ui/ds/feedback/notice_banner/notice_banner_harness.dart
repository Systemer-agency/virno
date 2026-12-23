import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `NoticeBanner`, the only banner of the program.
class NoticeBannerHarness extends Harness {
  NoticeBannerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NoticeBannerHarness>(
    'банер',
    _isBanner,
    NoticeBannerHarness.new,
  );

  static bool _isBanner(Widget w) => w is NoticeBanner;

  NoticeBanner get _banner {
    final e = element;
    if (e.widget is NoticeBanner) return e.widget as NoticeBanner;
    for (final d in descendantsOf(e)) {
      if (d.widget is NoticeBanner) return d.widget as NoticeBanner;
    }
    throw HarnessFailure('$description: це не NoticeBanner.');
  }

  StatusTone get tone => _banner.tone;

  /// The main line of the banner.
  String get message => _banner.text;

  /// The detail lines, as shown («• …»), without repeats of the message.
  List<String> get details => distinctDetails(_banner.text, _banner.details);

  /// The icon passed to the banner (`null` means the icon of its tone).
  IconData? get icon => _banner.icon;

  bool get isStrip => _banner.strip;
  bool get isDense => _banner.dense;
  bool get isBar => _banner.bar;

  /// The part of the message shown in bold, `null` if none.
  String? get strong => _banner.strong;

  /// The graphic before the message (`lead`), `null` if none.
  Widget? get lead => _banner.lead;

  Element? get _leadElement {
    final lead = _banner.lead;
    if (lead == null) return null;
    for (final d in descendantsOf(element)) {
      if (identical(d.widget, lead)) return d;
    }
    return null;
  }

  static Rect _rectOf(Element e) {
    final box = e.renderObject! as RenderBox;
    return box.localToGlobal(Offset.zero) & box.size;
  }

  /// Where the lead is on screen, `null` if none is laid out.
  Rect? get leadRect {
    final e = _leadElement;
    return e == null ? null : _rectOf(e);
  }

  /// The text colour around the lead (the lead paints its graphic in it).
  Color? get leadColor {
    final e = _leadElement;
    return e == null ? null : DefaultTextStyle.of(e).style.color;
  }

  /// The banner has the colours of an invitation (`highlight`).
  bool get isHighlight => _banner.highlight;

  /// The parts of the message shown bold ([DsFontWeight.strong] or more),
  /// as laid out.
  List<String> get boldParts => [
    for (final e in [element, ...descendantsOf(element)])
      if (e.widget is RichText) ..._bold((e.widget as RichText).text, null),
  ];

  static Iterable<String> _bold(InlineSpan span, FontWeight? inherited) sync* {
    if (span is! TextSpan) return;
    final weight = span.style?.fontWeight ?? inherited;
    final own = span.text;
    if (own != null &&
        own.isNotEmpty &&
        (weight?.value ?? 400) >= DsFontWeight.strong.value) {
      yield own;
    }
    for (final c in span.children ?? const <InlineSpan>[]) {
      yield* _bold(c, weight);
    }
  }

  /// The fill of the banner.
  Color? get backgroundColor {
    for (final d in descendantsOf(element)) {
      if (d.widget is Material) return (d.widget as Material).color;
    }
    return null;
  }

  /// The buttons of the banner (its actions and «Закрити»), in order.
  List<ButtonHarness> get buttons => all(ButtonHarness.kind);

  /// «Закрити» of the banner (`onClose`).
  ButtonHarness get closeButton => where(
    ButtonHarness.kind,
    (b) => b.tooltip == 'Закрити',
    what: '«Закрити»',
  );

  Future<void> close() => closeButton.tap();
}

extension NoticeBannerShape on NoticeBannerHarness {
  /// The first `Material` of the banner: its fill and its shape.
  Material get material =>
      first(WidgetHarness.ofType<Material>()).widgetAs<Material>();

  /// The corner radius of the banner (`BorderRadius.zero` for a strip).
  BorderRadiusGeometry get borderRadius =>
      (material.shape! as RoundedRectangleBorder).borderRadius;
}

/// How a banner lays out its message: a long message (a 1001 rejection of a
/// document that names the document and two dates) wraps onto as many lines as
/// it needs, and the banner cuts and clips none of it.
extension NoticeBannerLayout on NoticeBannerHarness {
  RenderParagraph get _messageParagraph {
    for (final e in [element, ...descendantsOf(element)]) {
      final r = e.renderObject;
      if (e.widget is RichText &&
          r is RenderParagraph &&
          // A lead appears in the text as a placeholder.
          r.text.toPlainText(includePlaceholders: false) == message) {
        return r;
      }
    }
    throw HarnessFailure('$description: немає тексту повідомлення.');
  }

  /// The message laid out without a line limit in the width it has; a
  /// lead in it is as big as it is laid out.
  TextPainter _unlimited(RenderParagraph p) {
    final spans = <PlaceholderSpan>[];
    p.text.visitChildren((s) {
      if (s is PlaceholderSpan) spans.add(s);
      return true;
    });
    final sizes = <Size>[];
    p.visitChildren((c) => sizes.add((c as RenderBox).size));
    final painter = TextPainter(
      text: p.text,
      textDirection: p.textDirection,
      textScaler: p.textScaler,
    );
    if (spans.isNotEmpty) {
      painter.setPlaceholderDimensions([
        for (var i = 0; i < spans.length; i++)
          PlaceholderDimensions(size: sizes[i], alignment: spans[i].alignment),
      ]);
    }
    return painter..layout(maxWidth: p.size.width);
  }

  /// The message as laid out on the screen.
  Rect get messageRect {
    final p = _messageParagraph;
    return MatrixUtils.transformRect(
      p.getTransformTo(null),
      Offset.zero & p.size,
    );
  }

  /// Whether the actions (and «Закрити») are under the message rather than
  /// beside it.
  bool get actionsUnderMessage {
    final text = messageRect;
    return buttons.every((b) => b.rect.top >= text.bottom);
  }

  /// The number of lines the message takes on screen.
  int get messageLineCount {
    final painter = _unlimited(_messageParagraph);
    final lines = painter.computeLineMetrics().length;
    painter.dispose();
    return lines;
  }

  /// The message is cut: beyond its line limit, ellipsized, lower than its
  /// whole text, or sticking out of the banner (so the banner clips it).
  bool get messageCut {
    final p = _messageParagraph;
    final painter = _unlimited(p);
    final fits = painter.height <= p.size.height + 0.5;
    painter.dispose();
    final box = MatrixUtils.transformRect(
      p.getTransformTo(null),
      Offset.zero & p.size,
    );
    final banner = rect;
    return p.didExceedMaxLines ||
        !fits ||
        box.bottom > banner.bottom + 0.5 ||
        box.right > banner.right + 0.5;
  }
}
