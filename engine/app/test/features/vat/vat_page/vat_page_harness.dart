// Harnesses for the VAT section (`VatPage`): the tabs, the tax invoice registry
// with its ЄРПН dialogs, the registration deadlines and the СЕА ПДВ balance.
// The return and the data table have their own files.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/vat/vat_page/sea_balance_view.dart';
import 'package:oblik/features/vat/vat_page/tax_invoice_registry.dart';
import 'package:oblik/features/vat/vat_page/vat_deadlines_view.dart';
import 'package:oblik/features/vat/vat_page/vat_page.dart';

import '../../../harness_core/harness.dart';
import '../erpn_dialogs/erpn_dialogs_harness.dart';
import 'vat_data_table_harness.dart';
import 'vat_declaration_harness.dart';

export '../erpn_dialogs/erpn_dialogs_harness.dart';

/// «ПДВ»: the page frame, the tab strip and the view of each tab.
class VatPageHarness extends Harness {
  VatPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<VatPageHarness>(
    'сторінка ПДВ',
    _isPage,
    VatPageHarness.new,
  );

  static bool _isPage(Widget w) => w is VatPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// The actions of the title bar: «Імпорт вхідних ПН і РК (XML)», the
  /// registers of issued and received invoices.
  ActionFoldHarness get titleActions => page.first(ActionFoldHarness.kind);

  /// «⋮» of the title bar (on a phone: the registers).
  ActionMoreButtonHarness get titleMore =>
      titleActions.first(ActionMoreButtonHarness.kind);
  AppTabBarHarness get tabs => first(AppTabBarHarness.kind);

  TaxInvoiceRegistryHarness get registry =>
      first(TaxInvoiceRegistryHarness.kind);
  VatDeadlinesViewHarness get deadlines => first(VatDeadlinesViewHarness.kind);
  SeaBalanceViewHarness get sea => first(SeaBalanceViewHarness.kind);
  VatDeclarationViewHarness get declaration =>
      first(VatDeclarationViewHarness.kind);
  VatDataTableViewHarness get dataTable => first(VatDataTableViewHarness.kind);
}

/// «Реєстр ПН»: the commands, the summary line, the grid and its totals.
class TaxInvoiceRegistryHarness extends Harness {
  TaxInvoiceRegistryHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<TaxInvoiceRegistryHarness>(
    'реєстр податкових накладних',
    _isRegistry,
    TaxInvoiceRegistryHarness.new,
  );

  static bool _isRegistry(Widget w) => w is TaxInvoiceRegistry;

  /// The grid `grid:vat.registry`.
  DenseTableHarness get table => grid('vat.registry');

  /// «Дата в ЄРПН»: the day of the simulated ЄРПН (today by default).
  FieldHarness get erpnDateField => field('erpnDate');

  // The commands are actions of the registry's `ActionHost`: the step of the
  // period and «Сформувати» are buttons, the rest are entries of «⋮».
  ButtonHarness get generateButton => button(const Key('action-generate'));
  ButtonHarness get submitButton => button(const Key('action-submit'));
  ButtonHarness get submitAllButton => button(const Key('action-submitAll'));
  ButtonHarness get explainButton => button(const Key('action-explain'));
  ButtonHarness get buyerRegisterButton =>
      button(const Key('action-buyerRegister'));
  ButtonHarness get historyButton => button(const Key('action-history'));

  /// Whether the command [id] of «⋮» can run and, when it cannot, why; the
  /// menu is closed again.
  Future<({bool enabled, String? reason})> command(String id) async {
    final menu = await moreActions.open();
    final state = (enabled: menu.canRun(id), reason: menu.reasonOf(id));
    await keys.escape();
    return state;
  }

  /// Chooses the command [id] of «⋮».
  Future<void> choose(String id) async => (await moreActions.open()).choose(id);

  /// «Усього: 4 • Не подано: 1 • … • Штрафи: …» as one line.
  String get summary =>
      byKey(WidgetHarness.kind, const Key('vat-summary')).value;

  /// «сума з ПДВ … грн» of the footer.
  String get totalWithVat =>
      byKey(WidgetHarness.kind, const Key('vat-registry-total')).value;

  /// «ПДВ … грн» of the footer.
  String get totalVat =>
      byKey(WidgetHarness.kind, const Key('vat-registry-vat')).value;

  /// The registry error (with «Повторити»).
  ErrorPanelHarness get error => first(ErrorPanelHarness.kind);

  /// Clicks the row whose «Номер» is [number] («ПН-000001 (чернетка)»).
  Future<void> selectRow(String number) => table.rowWithText(number).select();

  /// Ins in the grid: «Сформувати ПН за період».
  Future<void> generateWithKey() => keys.insertRow();

  /// F7: send the selected one to ЄРПН.
  Future<void> submitWithKey() => keys.press(LogicalKeyboardKey.f7);

  /// F8: the explanation of the selected suspended one.
  Future<void> explainWithKey() => keys.press(LogicalKeyboardKey.f8);

  /// F9: the buyer registers the selected decreasing РК (simulation).
  Future<void> buyerRegisterWithKey() => keys.press(LogicalKeyboardKey.f9);

  /// Enter: opens the selected document.
  Future<void> openWithKey() => keys.enter();

  // ---- the dialogs of the registry (in the overlay) ---------------------

  GenerateResultDialogHarness get generateResultDialog =>
      screen.generateResultDialog;

  /// «Відкрити» of the created invoice [id] in the result of the forming.
  ButtonHarness openGeneratedButton(String id) =>
      generateResultDialog.openButton(id);

  SubmitResultDialogHarness get submitResultDialog => screen.submitResultDialog;

  /// «Надати пояснення» of the submission result.
  ButtonHarness get submitResultExplainButton =>
      submitResultDialog.explainButton;

  ExplainDialogHarness get explainDialog => screen.explainDialog;

  FieldHarness get explainText => explainDialog.textField;

  ButtonHarness get explainSendButton => explainDialog.sendButton;

  BatchSubmitDialogHarness get batchSubmitDialog => screen.batchSubmitDialog;

  ErpnHistoryDialogHarness get historyDialog => screen.erpnHistoryDialog;

  /// «Провести чернетку ПН?» before sending a draft.
  ConfirmDialogHarness get postBeforeSubmitDialog =>
      screen.postBeforeSubmitDialog;

  /// «Провести і надіслати».
  ButtonHarness get postBeforeSubmitOkButton =>
      screen.button(const Key('post-before-submit-ok'));
}

/// «Строки реєстрації»: the filter, the counters and the grid.
class VatDeadlinesViewHarness extends Harness {
  VatDeadlinesViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<VatDeadlinesViewHarness>(
    'строки реєстрації',
    _isDeadlines,
    VatDeadlinesViewHarness.new,
  );

  static bool _isDeadlines(Widget w) => w is VatDeadlinesView;

  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// «Лише незареєстровані».
  DsCheckboxHarness get openOnly =>
      byKey(DsCheckboxHarness.kind, const Key('deadlines-open-only'));
}

/// «Рахунок СЕА ПДВ»: the limit, its components and the warnings.
class SeaBalanceViewHarness extends Harness {
  SeaBalanceViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SeaBalanceViewHarness>(
    'рахунок СЕА ПДВ',
    _isSea,
    SeaBalanceViewHarness.new,
  );

  static bool _isSea(Widget w) => w is SeaBalanceView;

  /// «Ліміт реєстрації вичерпано».
  WidgetHarness get exhaustedWarning =>
      byKey(WidgetHarness.kind, const Key('sea-exhausted'));
}
