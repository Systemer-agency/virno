import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `DsCheckboxField`, a yes/no field; Space toggles it, Enter moves on.
class DsCheckboxHarness extends Harness with DecoratedField {
  DsCheckboxHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsCheckboxHarness>(
    'позначка',
    _isCheckbox,
    DsCheckboxHarness.new,
  );

  static bool _isCheckbox(Widget w) => w is DsCheckboxField;

  String get label => widgetAs<DsCheckboxField>().label;
  bool get isChecked => widgetAs<DsCheckboxField>().value;

  /// The height of the laid out label: one line in a field as high as the
  /// others.
  double get labelHeight =>
      descendantsOf(element)
          .where(
            (e) => e.widget is RichText && e.renderObject is RenderParagraph,
          )
          .map((e) => (e.renderObject! as RenderParagraph).size.height)
          .firstOrNull ??
      0;

  @override
  bool get isEnabled => exists && widgetAs<DsCheckboxField>().onChanged != null;

  /// Among buttons, as wide as its label (`DsCheckboxField.inline`).
  bool get isInline => widgetAs<DsCheckboxField>().inline;

  /// Clicks the box.
  Future<void> toggle() async {
    await tester.tap(
      inside(find.byType(isInline ? Checkbox : CheckboxListTile)).first,
    );
    await settle();
  }

  /// The single semantics node that says [label].
  SemanticsNode get semanticsNode =>
      tester.getSemantics(find.bySemanticsLabel(label));

  /// Clicks the label next to the box.
  Future<void> clickLabel() async {
    await tester.tap(inside(find.text(label)));
    await settle();
  }
}
