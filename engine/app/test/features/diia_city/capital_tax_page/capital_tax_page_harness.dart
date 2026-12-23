// Drives «Податок на виведений капітал (Дія Сіті)» (`CapitalTaxPage`): the
// year's operations by kind, the totals and the deadlines.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/diia_city/capital_tax_page/capital_tax_page.dart';

import '../../../harness_core/harness.dart';

class CapitalTaxPageHarness extends Harness {
  CapitalTaxPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CapitalTaxPageHarness>(
    'податок на виведений капітал',
    _isPage,
    CapitalTaxPageHarness.new,
  );

  static bool _isPage(Widget w) => w is CapitalTaxPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// «Нова операція (Ins)» of the title bar.
  ButtonHarness get newButton =>
      first(ActionButtonsHarness.kind).action('create');

  /// The operation kinds with their base, credit and tax.
  DenseTableHarness get kinds =>
      byKey(DenseTableHarness.kind, const Key('capital-tax-kinds'));

  /// «Всього» under the table.
  GridFooterHarness get total =>
      byKey(GridFooterHarness.kind, const Key('capital-tax-total'));

  /// The reporting period and the deadlines.
  KeyValueListHarness get deadlines => first(KeyValueListHarness.kind);

  /// «У цьому році організація не на особливих умовах…».
  NoticeBannerHarness get notSpecial =>
      byKey(NoticeBannerHarness.kind, const Key('capital-tax-not-special'));
}
