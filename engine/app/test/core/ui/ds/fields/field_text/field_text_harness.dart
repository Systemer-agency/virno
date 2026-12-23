import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsFieldText`: the value line inside an `InputDecorator` (a read-only
/// field, a dropdown).
class DsFieldTextHarness extends Harness {
  DsFieldTextHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsFieldTextHarness>(
    'значення поля',
    _isFieldText,
    DsFieldTextHarness.new,
  );

  static bool _isFieldText(Widget w) => w is DsFieldText;

  Text get _text => first(WidgetHarness.ofType<Text>()).widgetAs<Text>();

  /// The line style requested by the component.
  TextStyle? get style => _text.style;

  int? get maxLines => _text.maxLines;
  TextOverflow? get overflow => _text.overflow;
  TextAlign? get textAlign => _text.textAlign;
}
