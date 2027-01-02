// Drives the «Створити» sheet of a phone, which the «+» of the bar under the page
// and «Ще N» of a section open.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/sections/section_page/create_sheet/create_sheet.dart';

import '../../../../harness_core/harness.dart';

class CreateSheetHarness extends Harness {
  CreateSheetHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CreateSheetHarness>(
    'аркуш «Створити»',
    _isSheet,
    CreateSheetHarness.new,
  );

  static bool _isSheet(Widget w) => w is CreateSheet;

  AppDialogHarness get dialog => first(AppDialogHarness.kind);

  /// The row of the action [code] (key `ws-create-<code>`).
  WidgetHarness row(String code) =>
      byKey(WidgetHarness.kind, Key('ws-create-$code'));

  /// «Усі види документів…».
  WidgetHarness get allTypes =>
      byKey(WidgetHarness.kind, const Key('ws-create-all'));

  /// The rows from the top: the actions, then «Усі види документів…».
  List<WidgetHarness> get rows => [
    for (final e in descendantsOf(element))
      if (keyName(e.widget.key) case final k?
          when k.startsWith('ws-create-') && k != 'ws-create-sheet')
        byKey(WidgetHarness.kind, Key(k)),
  ];

  /// The name of each row (the line under it is not included).
  List<String> get labels => [for (final r in rows) r.texts.first];

  /// The heights of the rows.
  List<double> get rowHeights => [for (final r in rows) r.size.height];
}
