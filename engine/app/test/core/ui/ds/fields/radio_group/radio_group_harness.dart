import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `DsRadioGroup`, a few options shown at once; an option is found by
/// its value, through the semantics identifier `option:<value>`.
class DsRadioGroupHarness extends Harness {
  DsRadioGroupHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsRadioGroupHarness>(
    'перемикач',
    _isGroup,
    DsRadioGroupHarness.new,
  );

  static bool _isGroup(Widget w) => w is DsRadioGroup;

  DsRadioGroup<Object?> get _group => widgetAs<DsRadioGroup<Object?>>();

  /// The currently chosen value (`null` if none).
  Object? get value => _group.value;

  /// The option values, in order.
  List<Object?> get values => [for (final o in _group.options) o.value];

  /// The option labels, in order.
  List<String> get labels => [for (final o in _group.options) o.label];

  @override
  bool get isEnabled => exists && _group.onChanged != null;

  static final _tile = WidgetHarness.ofType<RadioListTile<Object?>>();

  /// The option for [value]: its tile with the radio button and the label (the
  /// `option:<value>` node of the semantics tree; the tile merges its
  /// semantics, and the identifier is on the label inside it).
  WidgetHarness option(Object? value) => where(
    _tile,
    (t) => t.widgetAs<RadioListTile<Object?>>().value == value,
    what: 'варіант «$value»',
  );

  /// The `option:<value>` identifiers of the options in the semantics tree, in
  /// order.
  List<String> get optionIds => [
    for (final id in semanticsIds)
      if (id.startsWith('option:')) id,
  ];

  /// The value of the option with the keyboard focus (`null` if the focus is
  /// not in the group).
  Object? get focusedValue {
    for (final v in values) {
      if (option(v).hasFocus) return v;
    }
    return null;
  }

  /// Clicks the variant of [value].
  Future<void> choose(Object? value) => option(value).tap();
}
