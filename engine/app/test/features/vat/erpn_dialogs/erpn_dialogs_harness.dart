// Harnesses for the ЄРПН dialogs (`erpn_dialogs.dart`): the explanation of a
// suspended tax invoice, the submission result, the receipts, the batch result,
// the result of «Сформувати ПН за період» and «Провести чернетку ПН?». `show…`
// functions build the dialogs, so each harness is found by the key of its
// `AppDialog`.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

/// «Пояснення до зупиненої ПН …» (`explain-dialog`).
class ExplainDialogHarness extends AppDialogHarness {
  ExplainDialogHarness(super.tester, super.root, super.description);

  static const dialogKey = Key('explain-dialog');

  static const kind = HarnessKind<ExplainDialogHarness>(
    'пояснення до ПН',
    _isDialog,
    ExplainDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// «Пояснення *» (the field `text` of the dialog's form).
  FieldHarness get textField => field('text');

  /// «Надіслати (Ctrl+Enter)».
  ButtonHarness get sendButton => button(const Key('explain-send'));
}

/// «ПН …: результат реєстрації» (`submit-result-dialog`).
class SubmitResultDialogHarness extends AppDialogHarness {
  SubmitResultDialogHarness(super.tester, super.root, super.description);

  static const dialogKey = Key('submit-result-dialog');

  static const kind = HarnessKind<SubmitResultDialogHarness>(
    'результат реєстрації ПН',
    _isDialog,
    SubmitResultDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// «Надати пояснення» (a suspended invoice only).
  ButtonHarness get explainButton => button(const Key('submit-result-explain'));

  /// The deadline, the delay, the penalty and the shortage of СЕА ПДВ.
  KeyValueListHarness get facts => first(KeyValueListHarness.kind);

  /// The warnings under the facts (the shortage, the suspension).
  List<String> get notices => [
    for (final b in all(NoticeBannerHarness.kind)) b.message,
  ];

  /// The warnings of the call (`warnings` of `vat.erpn.submit`).
  ServerNoticesHarness get warnings =>
      byKey(ServerNoticesHarness.kind, const Key('submit-result-warnings'));
}

/// «Квитанції ЄРПН: …» (`erpn-history`).
class ErpnHistoryDialogHarness extends AppDialogHarness {
  ErpnHistoryDialogHarness(super.tester, super.root, super.description);

  static const dialogKey = Key('erpn-history');

  static const kind = HarnessKind<ErpnHistoryDialogHarness>(
    'квитанції ЄРПН',
    _isDialog,
    ErpnHistoryDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The receipt [index] (from 0, oldest first).
  WidgetHarness receipt(int index) =>
      byKey(WidgetHarness.kind, Key('erpn-receipt-$index'));
}

/// «Надсилання ПН до ЄРПН» (`batch-submit-dialog`).
class BatchSubmitDialogHarness extends AppDialogHarness {
  BatchSubmitDialogHarness(super.tester, super.root, super.description);

  static const dialogKey = Key('batch-submit-dialog');

  static const kind = HarnessKind<BatchSubmitDialogHarness>(
    'надсилання ПН',
    _isDialog,
    BatchSubmitDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The counters by status.
  KeyValueListHarness get counts => first(KeyValueListHarness.kind);

  /// «Не вдалося надіслати:» with the failures.
  NoticeBannerHarness get errors =>
      byKey(NoticeBannerHarness.kind, const Key('batch-errors'));

  /// The result line of document [number]: «РК-000002: Відмовлено — …».
  String resultOf(String number) =>
      byKey(WidgetHarness.kind, Key('batch-result-$number')).value;

  /// The call warnings for document [number].
  ServerNoticesHarness warningsOf(String number) =>
      byKey(ServerNoticesHarness.kind, Key('batch-warnings-$number'));
}

/// «Формування ПН: …» (`generate-result-dialog`).
class GenerateResultDialogHarness extends AppDialogHarness {
  GenerateResultDialogHarness(super.tester, super.root, super.description);

  static const dialogKey = Key('generate-result-dialog');

  static const kind = HarnessKind<GenerateResultDialogHarness>(
    'результат формування ПН',
    _isDialog,
    GenerateResultDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The created invoice [id].
  WidgetHarness created(String id) =>
      byKey(WidgetHarness.kind, Key('generated-$id'));

  /// «Відкрити» of the created invoice [id].
  ButtonHarness openButton(String id) =>
      byKey(ButtonHarness.kind, Key('generated-$id'));

  /// The warnings of the run (`warnings` of `vat.taxInvoice.generate`).
  ServerNoticesHarness get warnings =>
      byKey(ServerNoticesHarness.kind, const Key('generated-warnings'));
}

/// The ЄРПН dialogs on the screen, each found by its key.
extension ErpnDialogs on Harness {
  ExplainDialogHarness get explainDialog =>
      byKey(ExplainDialogHarness.kind, ExplainDialogHarness.dialogKey);

  SubmitResultDialogHarness get submitResultDialog => byKey(
    SubmitResultDialogHarness.kind,
    SubmitResultDialogHarness.dialogKey,
  );

  ErpnHistoryDialogHarness get erpnHistoryDialog =>
      byKey(ErpnHistoryDialogHarness.kind, ErpnHistoryDialogHarness.dialogKey);

  BatchSubmitDialogHarness get batchSubmitDialog =>
      byKey(BatchSubmitDialogHarness.kind, BatchSubmitDialogHarness.dialogKey);

  GenerateResultDialogHarness get generateResultDialog => byKey(
    GenerateResultDialogHarness.kind,
    GenerateResultDialogHarness.dialogKey,
  );

  /// «Провести чернетку ПН?» (`post-before-submit`).
  ConfirmDialogHarness get postBeforeSubmitDialog =>
      byKey(ConfirmDialogHarness.kind, const Key('post-before-submit'));

  /// «Немає що надіслати»: every unsent document is a draft in the locked
  /// period (`submit-nothing-dialog`).
  AppDialogHarness get submitNothingDialog =>
      byKey(AppDialogHarness.kind, const Key('submit-nothing-dialog'));
}
