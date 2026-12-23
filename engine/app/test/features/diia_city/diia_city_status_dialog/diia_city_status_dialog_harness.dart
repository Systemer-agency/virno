// Drives «Статус резидента Дія Сіті: новий запис» (`DiiaCityStatusDialog`): the
// event, the record's fields by name and «Записати (Ctrl+Enter)».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/diia_city/diia_city_status_dialog/diia_city_status_dialog.dart';

import '../../../harness_core/harness.dart';

class DiiaCityStatusDialogHarness extends AppDialogHarness {
  DiiaCityStatusDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DiiaCityStatusDialogHarness>(
    'запис статусу резидента Дія Сіті',
    _isDialog,
    DiiaCityStatusDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is DiiaCityStatusDialog;

  /// «Подія»: набуття статусу, зміна режиму, втрата статусу.
  DsDropdownHarness get event => field('event').dropdown;

  /// «Записати (Ctrl+Enter)».
  BusyButtonHarness get saveButton =>
      byKey(BusyButtonHarness.kind, const Key('diia-status-save'));

  /// The explanation of the event under the fields.
  WidgetHarness get note =>
      byKey(WidgetHarness.kind, const Key('diia-status-note'));
}
