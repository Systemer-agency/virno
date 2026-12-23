// Drives `FormBuilder`, the form built from the model's fields: the fields it
// shows, the grid they are laid out on, and the «Усі реквізити» switch.
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/form_builder/form_builder.dart';

import '../../../harness_core/harness.dart';
import '../form_grid/form_grid_harness.dart';

/// `FormBuilder`: its fields (`field(name)`, `fields`), the grid and the
/// switch «Усі реквізити (ще N)» / «Лише основні».
class FormBuilderHarness extends Harness {
  FormBuilderHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FormBuilderHarness>(
    'форма',
    _isBuilder,
    FormBuilderHarness.new,
  );

  static bool _isBuilder(Widget w) => w is FormBuilder;

  FormBuilderState get _state => stateAs<FormBuilderState>();

  /// The grid the fields are laid out on.
  FormGridHarness get grid => first(FormGridHarness.kind);

  /// The names of the shown fields, in grid order.
  List<String> get fieldNames => grid.fieldOrder;

  /// «Усі реквізити (ще N)» / «Лише основні».
  ButtonHarness get allFieldsButton =>
      byKey(ButtonHarness.kind, FormBuilder.allFieldsKey);

  /// Alt+A in the form: the switch of the quick form.
  Future<void> toggleAllFields() => keys.alt(LogicalKeyboardKey.keyA);

  /// What the form does after a failed save.
  Future<void> focusFirstError() async {
    _state.focusFirstError();
    await settle();
  }
}
