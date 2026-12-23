// Harnesses for the «Декларація» tab (`VatDeclarationView`): the totals, the
// XML viewer, the warning above a filed return that changed (`VatFiledBanner`),
// the «Від'ємне значення» block (`VatReturnSettingsBlock`) and the «Уточнюючий
// розрахунок з ПДВ» strip (`VatCorrectionStrip`) on its document form.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/vat/vat_page/vat_declaration_view.dart';
import 'package:oblik/features/vat/vat_page/vat_return_settings_block.dart';

import '../../../harness_core/harness.dart';
import '../../../core/ui/xml_viewer/xml_viewer_harness.dart';

export '../../../core/ui/xml_viewer/xml_viewer_harness.dart';

class VatDeclarationViewHarness extends Harness {
  VatDeclarationViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<VatDeclarationViewHarness>(
    'декларація з ПДВ',
    _isDeclaration,
    VatDeclarationViewHarness.new,
  );

  static bool _isDeclaration(Widget w) => w is VatDeclarationView;

  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// «До сплати»: its label and amount.
  WidgetHarness get payable =>
      byKey(WidgetHarness.kind, const Key('decl-payable'));

  /// «До відшкодування / зарахування».
  WidgetHarness get refundable =>
      byKey(WidgetHarness.kind, const Key('decl-refundable'));

  /// The period of the return with its deadlines («II квартал 2027 року ·
  /// подати до … · сплатити до …»).
  WidgetHarness get periodLine =>
      byKey(WidgetHarness.kind, const Key('decl-period'));

  /// «XML для ДПС»: the package of this return in «Регламентована звітність».
  ButtonHarness get regformsButton => button(const Key('decl-regforms'));

  /// «Перегляд рядків (Alt+X)».
  ButtonHarness get xmlButton => button(const Key('decl-xml'));

  /// «Оновити» (an icon button: its tooltip is its only name).
  ButtonHarness get refreshButton => buttonWithTooltip('Оновити');

  /// The warning above a filed return whose books changed.
  VatFiledBannerHarness get filedBanner =>
      byKey(VatFiledBannerHarness.kind, VatFiledBannerHarness.bannerKey);

  /// The block «Від'ємне значення».
  VatReturnSettingsHarness get settings => first(VatReturnSettingsHarness.kind);

  /// Opens the XML viewer.
  Future<XmlViewerDialogHarness> openXml() async {
    await xmlButton.tap();
    return screen.byKey(
      XmlViewerDialogHarness.kind,
      XmlViewerDialogHarness.dialogKey,
    );
  }
}

/// `VatFiledBanner` (a `NoticeBanner` with its key): the text and the
/// action the plan offers.
class VatFiledBannerHarness extends NoticeBannerHarness {
  VatFiledBannerHarness(super.tester, super.root, super.description);

  static const bannerKey = Key('vat-filed-banner');

  static const kind = HarnessKind<VatFiledBannerHarness>(
    'попередження про зміни поданої декларації',
    _isBanner,
    VatFiledBannerHarness.new,
  );

  static bool _isBanner(Widget w) => w is NoticeBanner;

  /// «Скласти уточнюючий розрахунок» (plan `CORRECTION`). Looked up on the
  /// screen: absent with the banner too.
  ButtonHarness get correctionButton =>
      screen.button(const Key('vat-filed-correction'));

  /// «Звітна нова» (plan `NEW`).
  ButtonHarness get newReturnButton =>
      screen.button(const Key('vat-filed-new'));
}

/// The VAT harnesses that live outside of the declaration tab: the filed
/// banner of the regforms panel, the strip of the correction document.
extension VatScreenLookup on Harness {
  /// The warning «Дані … змінилися після подання» wherever it is shown.
  VatFiledBannerHarness get vatFiledBanner =>
      byKey(VatFiledBannerHarness.kind, VatFiledBannerHarness.bannerKey);

  /// The «Уточнюючий розрахунок з ПДВ» strip on its form.
  VatCorrectionStripHarness get vatCorrectionStrip =>
      byKey(VatCorrectionStripHarness.kind, VatCorrectionStripHarness.stripKey);
}

/// `VatCorrectionStrip`: the result of the calculation and «Створити» for the
/// next period in the chain.
class VatCorrectionStripHarness extends NoticeBannerHarness {
  VatCorrectionStripHarness(super.tester, super.root, super.description);

  static const stripKey = Key('vat-correction-strip');

  static const kind = HarnessKind<VatCorrectionStripHarness>(
    'смуга уточнюючого розрахунку',
    _isStrip,
    VatCorrectionStripHarness.new,
  );

  static bool _isStrip(Widget w) => w is NoticeBanner;

  /// «Створити»: a calculation for the first period of the chain.
  ButtonHarness get createNextButton =>
      button(const Key('vat-correction-create-next'));
}

/// `VatReturnSettingsBlock` «Від'ємне значення»: the amount fields, the
/// bank account, the payments in other taxes, «Записати (Ctrl+S)».
class VatReturnSettingsHarness extends Harness {
  VatReturnSettingsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<VatReturnSettingsHarness>(
    'від\'ємне значення',
    _isBlock,
    VatReturnSettingsHarness.new,
  );

  static bool _isBlock(Widget w) => w is VatReturnSettingsBlock;

  /// The block's card (absent while the block is not offered).
  TitledCardHarness get card =>
      byKey(TitledCardHarness.kind, const Key('vat-settings'));

  /// «Доступно до відшкодування: …».
  String get available =>
      byKey(WidgetHarness.kind, const Key('vat-settings-available')).value;

  /// The payments in other taxes (row 20.2.2).
  DenseTableHarness get payments =>
      byKey(DenseTableHarness.kind, const Key('vat-settings-payments'));

  /// «Податок» of the payment being entered (`field:tax`).
  FieldHarness get paymentTax => field('tax');

  /// «Рахунок у Казначействі» of the payment being entered.
  FieldHarness get paymentAccount => field('paymentTreasuryAccount');

  /// «Сума» of the payment being entered (Enter adds the row).
  FieldHarness get paymentAmount => field('paymentAmount');

  /// «Записати (Ctrl+S)»: an action of the block's `ActionHost`.
  ButtonHarness get saveButton => button(const Key('action-save'));

  /// «Є незаписані зміни».
  WidgetHarness get dirtyMark =>
      byKey(WidgetHarness.kind, const Key('vat-settings-dirty'));
}
