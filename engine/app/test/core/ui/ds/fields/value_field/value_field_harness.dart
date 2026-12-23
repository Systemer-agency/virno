import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsValueField`: a value chosen elsewhere (the group of an element, a
/// date parameter) with its in-field buttons.
class DsValueFieldHarness extends Harness with DecoratedField {
  DsValueFieldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsValueFieldHarness>(
    'поле значення',
    _isValue,
    DsValueFieldHarness.new,
  );

  static bool _isValue(Widget w) => w is DsValueField;

  String get label => widgetAs<DsValueField>().label;

  @override
  String get text => widgetAs<DsValueField>().text;

  bool get isReadOnly => widgetAs<DsValueField>().readOnly;
}
