import 'package:material_ui/material_ui.dart';

import '../../../../harness_core/harness.dart';

/// The dialogs on the screen (they live in the overlay): the top-most one
/// of each kind.
extension DialogLookup on Harness {
  /// The top-most `AppDialog`.
  AppDialogHarness get dialog => last(AppDialogHarness.kind);

  /// The top-most `showConfirmDialog`.
  ConfirmDialogHarness get confirmDialog => last(ConfirmDialogHarness.kind);

  /// The `showUnsavedChangesDialog` with keys `<prefix>-…`.
  UnsavedChangesDialogHarness unsavedDialog({String prefix = 'unsaved'}) =>
      byKey(UnsavedChangesDialogHarness.kind, Key('$prefix-dialog'));

  /// The top-most `DrillMenuDialog`.
  DrillMenuDialogHarness get drillMenu => last(DrillMenuDialogHarness.kind);

  /// The month picker.
  MonthPickerDialogHarness get monthPicker =>
      last(MonthPickerDialogHarness.kind);

  /// The top-most picker of a reference.
  PickerDialogHarness get picker => last(PickerDialogHarness.kind);

  /// The calendar of a date field.
  DatePickerHarness get datePicker => last(DatePickerHarness.kind);

  /// The dialog `dialog:<id>` (`confirm`, `unsaved`, the id of a form
  /// dialog) by its semantics identifier.
  AppDialogHarness dialogWithId(String id) =>
      byId(AppDialogHarness.kind, 'dialog:$id');

  /// The motion of the top-most dialog.
  DialogTransitionHarness get dialogMotion =>
      last(DialogTransitionHarness.kind);

  /// The top-most bottom sheet.
  AppSheetHarness get sheet => last(AppSheetHarness.kind);

  /// How many `AppDialog`s are open.
  int get dialogCount => count(AppDialogHarness.kind);
}
