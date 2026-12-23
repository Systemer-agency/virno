// Harness of «Фінансові умови» of a contract card
// (`FinanceContractPanels`): «Розрахувати графік», «Створити графік» and
// the state on a date (`FinanceStateView`).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/finance/finance_panel.dart';

import '../../harness_core/harness.dart';
import 'schedule_preview_dialog/schedule_preview_dialog_harness.dart';

class FinanceContractPanelsHarness extends Harness {
  FinanceContractPanelsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FinanceContractPanelsHarness>(
    'фінансові умови договору',
    _isPanels,
    FinanceContractPanelsHarness.new,
  );

  static bool _isPanels(Widget w) => w is FinanceContractPanels;

  /// «Розрахувати графік (F9)».
  ButtonHarness get calcButton => button(const Key('action-calculate'));

  /// «Створити графік».
  ButtonHarness get createScheduleButton =>
      button(const Key('action-createSchedule'));

  /// The value of the state with [key] (`finance-principal`,
  /// `finance-next`…) as shown.
  String stateValue(String key) => byKey(WidgetHarness.kind, Key(key)).value;

  /// A click on «Розрахувати графік»: the preview on the screen.
  Future<SchedulePreviewDialogHarness> calculate() async {
    await calcButton.tap();
    return screen.schedulePreview;
  }

  /// A click on «Створити графік».
  Future<void> createSchedule() => createScheduleButton.tap();
}
