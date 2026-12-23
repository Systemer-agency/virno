// Drives a processor page (`ProcessorPage`): the parameters, the «Виконати
// (Ctrl+Enter)» command, the confirmation and the result.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/sections/processor_page/processor_page.dart';

import '../../../harness_core/harness.dart';

class ProcessorHarness extends Harness {
  ProcessorHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ProcessorHarness>(
    'обробка',
    _isProcessor,
    ProcessorHarness.new,
  );

  static bool _isProcessor(Widget w) => w is ProcessorPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);
  String get title => page.title;

  /// The parameter [name] (the form's field `field:<name>`): pass the harness
  /// kind of its type, as in `processor.param(FieldHarness.kind, 'period')`, or
  /// `TextFieldHarness`, `DsCheckboxHarness`.
  T param<T extends Harness>(HarnessKind<T> kind, String name) =>
      byKey(kind, Key('field:$name'));

  /// The main button: the command `run` of the processor.
  ButtonHarness get runButton => button(const Key('action-run'));

  /// «←» «Назад (Esc)» of the title bar: the page under it or the section.
  ToolbarIconButtonHarness get backButton => page.backButton;

  /// Ctrl+Enter: runs the processor.
  Future<void> run() => keys.submit();

  /// The confirmation before a run that changes data.
  ConfirmDialogHarness get confirmDialog => screen.byKey(
    ConfirmDialogHarness.kind,
    const Key('processor-confirm-dialog'),
  );

  /// The error of reading the method (`api.method`), with «Повторити».
  ErrorPanelHarness get error => first(ErrorPanelHarness.kind);

  /// The result of the run.
  WidgetHarness get result =>
      byKey(WidgetHarness.kind, const Key('processor-result'));
}
