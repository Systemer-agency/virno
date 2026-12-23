// Harness of the ЄРПН strip of a tax invoice or adjustment (`ErpnStrip`,
// an addition of `vat` to the document form): the state of the
// registration and «Квитанції».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/vat/erpn_strip/erpn_strip.dart';

import '../../../harness_core/harness.dart';

class ErpnStripHarness extends Harness {
  ErpnStripHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ErpnStripHarness>(
    'смуга ЄРПН',
    _isStrip,
    ErpnStripHarness.new,
  );

  static bool _isStrip(Widget w) => w is ErpnStrip;

  /// The strip banner itself (its tone and text).
  NoticeBannerHarness get banner =>
      byKey(NoticeBannerHarness.kind, const Key('erpn-strip'));

  /// «Квитанції».
  ButtonHarness get receiptsButton =>
      byKey(ButtonHarness.kind, const Key('erpn-receipts'));

  /// Opens the ЄРПН receipts; the dialog is on the screen.
  Future<AppDialogHarness> openReceipts() async {
    await receiptsButton.tap();
    return screen.byKey(AppDialogHarness.kind, const Key('erpn-history'));
  }
}

extension DocumentFormErpn on DocumentFormHarness {
  /// The ЄРПН state of a tax invoice (a strip over the header).
  ErpnStripHarness get erpnStrip => first(ErpnStripHarness.kind);

  /// Opens the ЄРПН receipts from the strip; the dialog is on the screen.
  Future<AppDialogHarness> openErpnReceipts() => erpnStrip.openReceipts();
}
