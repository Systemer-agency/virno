import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsReadOnlyField`: «Номер» of a document and other shown values.
class DsReadOnlyFieldHarness extends Harness with DecoratedField {
  DsReadOnlyFieldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsReadOnlyFieldHarness>(
    'поле лише для читання',
    _isReadOnly,
    DsReadOnlyFieldHarness.new,
  );

  static bool _isReadOnly(Widget w) => w is DsReadOnlyField;

  String get label => widgetAs<DsReadOnlyField>().label;

  @override
  String get text => widgetAs<DsReadOnlyField>().text;

  @override
  bool get isEnabled => false;
}
