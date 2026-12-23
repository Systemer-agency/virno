// Harness of `OverflowText`: a text cut with an ellipsis that shows its full
// text on hover when it does not fit (or an explicit tooltip always).
import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/overflow_text/overflow_text.dart';

import '../../../harness_core/harness.dart';

class OverflowTextHarness extends Harness {
  OverflowTextHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<OverflowTextHarness>(
    'текст з трикрапкою',
    _isOverflowText,
    OverflowTextHarness.new,
  );

  static bool _isOverflowText(Widget w) => w is OverflowText;

  /// The whole text (what is laid out, before the ellipsis).
  String get fullText => widgetAs<OverflowText>().text;

  /// The message of the tooltip on hover; `null` when the text fits and
  /// has no explicit tooltip.
  String? get tooltip {
    final tips = all(WidgetHarness.ofType<Tooltip>());
    return tips.isEmpty ? null : tips.first.widgetAs<Tooltip>().message;
  }

  /// How many lines the text takes.
  int get shownLines {
    for (final e in descendantsOf(element)) {
      if (e.renderObject case final RenderParagraph p) {
        final line = p.getFullHeightForCaret(const TextPosition(offset: 0));
        return (p.size.height / line).round();
      }
    }
    return 0;
  }

  /// What the text says in the semantics tree, its labels and tooltips one per
  /// line: what a screen reader says and a browser script reads from the cell.
  String get spoken {
    final lines = <String>[];
    void visit(SemanticsNode node) {
      final data = node.getSemanticsData();
      for (final s in [data.tooltip, data.label]) {
        if (s.isNotEmpty) lines.add(s);
      }
      node.visitChildren((child) {
        visit(child);
        return true;
      });
    }

    visit(tester.getSemantics(root));
    return lines.join('\n');
  }
}
