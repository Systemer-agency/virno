// Harness of «Дія Сіті: відповідність вимогам» (`DiiaCityCompliancePage`):
// the twelve months of the year and the details of the selected one.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/diia_city/diia_city_compliance_page/diia_city_compliance_page.dart';

import '../../../harness_core/harness.dart';

class DiiaCityCompliancePageHarness extends Harness {
  DiiaCityCompliancePageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DiiaCityCompliancePageHarness>(
    'відповідність вимогам Дія Сіті',
    _isPage,
    DiiaCityCompliancePageHarness.new,
  );

  static bool _isPage(Widget w) => w is DiiaCityCompliancePage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// The months of the working year.
  DenseTableHarness get months =>
      byKey(DenseTableHarness.kind, const Key('diia-compliance-months'));

  /// The basis of a manual record, the surcharges per person and the key hints.
  WidgetHarness get details =>
      byKey(WidgetHarness.kind, const Key('diia-compliance-details'));

  /// The buttons of the page («Річний ліміт доходу спеціалістів», «Закриття
  /// місяця»).
  ActionButtonsHarness get actions => first(ActionButtonsHarness.kind);

  /// «Річний ліміт доходу спеціалістів».
  ButtonHarness get limitButton => actions.action('limitReport');

  /// The buttons of the selected month under the table: «Встановити ознаки
  /// вручну» (`manual`) and «Зняти ручний запис за …» (`clearManual`).
  ActionButtonsHarness get monthActions =>
      details.first(ActionButtonsHarness.kind);
}
