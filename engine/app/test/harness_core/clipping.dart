// The texts that a screen does not show in full (for the generic run over the
// screens): a harness reads them over any component, and a test asserts that
// there are none: «жодна сума з «…», жоден підпис шапки».
//
// A harness never asserts (test/architecture/a4_rules.dart): these are lookups,
// and the checks are in the tests.

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show Tooltip;
import 'package:oblik/core/ui/ds/grid/grid_header_label/grid_header_label.dart';

import 'core.dart';

/// Why a text is not shown whole.
enum ClipKind {
  /// More lines than `maxLines` allows (the «…» of an ellipsis, a cut line).
  lines,

  /// One line wider than its box (`softWrap: false`).
  width,

  /// The lines do not fit the height of the box.
  height,
}

/// A text the screen does not show whole.
class ClippedText {
  const ClippedText({
    required this.text,
    required this.kind,
    required this.ellipsis,
    required this.place,
    required this.header,
    required this.rect,
    this.inTooltip = false,
  });

  /// The whole text.
  final String text;
  final ClipKind kind;

  /// The cut is shown as «…» (`TextOverflow.ellipsis`).
  final bool ellipsis;

  /// Where the text is: the semantic identifier of the nearest node that has
  /// one (`grid:sales/3/amount` is a cell of a table,
  /// `table:goods/1/field: price` a cell of a table part), `header:<label>` for
  /// a column header of a grid, otherwise empty.
  final String place;

  /// A column header of a grid (`GridHeaderLabel`).
  final bool header;

  /// Where it is in the window.
  final Rect rect;

  /// A tooltip around it has the whole text, so hovering shows it in full.
  final bool inTooltip;

  /// A cell or a column header of a table, grid or report.
  bool get inCell =>
      header ||
      (place.startsWith('grid:') && place.split('/').length >= 3) ||
      (place.startsWith('table:') && place.contains('/field:'));

  @override
  String toString() {
    final at = place.isEmpty ? '' : ' [$place]';
    final how = switch (kind) {
      ClipKind.lines => ellipsis ? 'обрізано «…»' : 'обрізано за рядками',
      ClipKind.width => 'ширше за поле',
      ClipKind.height => 'вище за поле',
    };
    return '«$text»$at — $how';
  }
}

/// The texts under a component the screen does not show whole.
extension Clipping on Harness {
  /// Every clipped text under the component: cut by `maxLines` (also the «…» of
  /// an ellipsis), wider than its box on one line, or taller than its box.
  /// Offstage texts, texts of zero size and invisible texts (wholly
  /// transparent, such as the hint of a filled field) are skipped; the value of
  /// a text field (`EditableText`) scrolls, so it does not count as cut.
  List<ClippedText> clippedTexts() {
    final out = <ClippedText>[];
    for (final e in [element, ...descendantsOf(element)]) {
      if (e.widget is! RichText || e is! RenderObjectElement) continue;
      final p = e.renderObject;
      if (p is! RenderParagraph || !p.attached || !p.hasSize) continue;
      if (p.size.isEmpty) continue;
      // The hint of a filled field or a faded text is not seen, so it is not
      // cut.
      if (_invisible(p)) continue;
      final kind = _clipOf(p);
      if (kind == null) continue;
      final header = _ancestor<GridHeaderLabel>(e);
      out.add(
        ClippedText(
          text: p.text.toPlainText(),
          kind: kind,
          ellipsis: p.overflow == TextOverflow.ellipsis,
          place: header != null
              ? 'header:${header.label}'
              : (_semanticsIdOf(e) ?? ''),
          header: header != null,
          rect: p.localToGlobal(Offset.zero) & p.size,
          inTooltip: _tooltipHas(e, p.text.toPlainText()),
        ),
      );
    }
    return out;
  }

  /// The cells and column headers of the tables, grids and reports under the
  /// component whose text is truncated with «…».
  List<ClippedText> ellipsizedCells() => [
    for (final c in clippedTexts())
      if (c.inCell && c.ellipsis) c,
  ];
}

/// How a paragraph is cut; `null` if it is shown in full.
ClipKind? _clipOf(RenderParagraph p) {
  if (p.didExceedMaxLines) return ClipKind.lines;
  const slack = 0.5;
  final oneLine = !p.softWrap || p.maxLines == 1;
  if (oneLine &&
      p.getMaxIntrinsicWidth(double.infinity) > p.size.width + slack) {
    return ClipKind.width;
  }
  if (p.getMaxIntrinsicHeight(p.size.width) > p.size.height + slack) {
    return ClipKind.height;
  }
  return null;
}

/// [p] is not seen: its colour or a layer of opacity around it is wholly
/// transparent (`InputDecorator` fades the hint of a filled field out).
bool _invisible(RenderParagraph p) {
  if (p.text.style?.color?.a == 0) return true;
  for (RenderObject? o = p.parent; o != null; o = o.parent) {
    if (o is RenderOpacity && o.opacity == 0) return true;
    if (o is RenderAnimatedOpacity && o.opacity.value == 0) return true;
    if (o is RenderSliverOpacity && o.opacity == 0) return true;
  }
  return false;
}

/// Whether a tooltip around [e] shows the whole [text].
bool _tooltipHas(Element e, String text) {
  final t = text.trim();
  if (t.isEmpty) return false;
  var has = false;
  e.visitAncestorElements((a) {
    if (a.widget case Tooltip(:final message?) when message.contains(t)) {
      has = true;
      return false;
    }
    return true;
  });
  return has;
}

/// The nearest ancestor widget of type [W] of [e].
W? _ancestor<W extends Widget>(Element e) {
  W? found;
  e.visitAncestorElements((a) {
    if (a.widget case final W w) {
      found = w;
      return false;
    }
    return true;
  });
  return found;
}

/// The semantic identifier of [e] or of its nearest ancestor that has one
/// (`Semantics(identifier: …)`, `withSemanticsId`).
String? _semanticsIdOf(Element e) {
  String? id;
  bool check(Element x) {
    final w = x.widget;
    if (w is Semantics) {
      final v = w.properties.identifier;
      if (v != null && v.isNotEmpty) {
        id = v;
        return false;
      }
    }
    return true;
  }

  if (check(e)) e.visitAncestorElements(check);
  return id;
}
