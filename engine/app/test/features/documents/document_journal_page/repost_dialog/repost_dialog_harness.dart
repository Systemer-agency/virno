// Harness of «Перепровести документи за період» (`RepostDialog`): the
// period, «Перепровести», the summary and the lines of the errors.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';

/// The dialog of group reposting (`repost_dialog.dart`).
class RepostDialogHarness extends AppDialogHarness {
  RepostDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RepostDialogHarness>(
    'перепроведення за період',
    _isDialog,
    RepostDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  FieldHarness get from => field('from');
  FieldHarness get to => field('to');

  /// The frame «Період» of both dates: its message under it.
  DsPeriodRangeFieldHarness get period => periodField;

  /// «Перепровести» / «Перепровести ще раз» (Ctrl+Enter).
  ButtonHarness get runButton => button(const Key('action-repost'));

  Future<void> run() => runButton.tap();

  /// «Перепроведено документів: 3, з помилками: 1».
  String get summary =>
      byKey(WidgetHarness.kind, const Key('repost-summary')).value;

  /// The error line of the document [id] (a click opens the document).
  WidgetHarness error(String id) =>
      byKey(WidgetHarness.kind, Key('repost-error-$id'));
}
