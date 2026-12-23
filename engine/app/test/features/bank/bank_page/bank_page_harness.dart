// Harness of the bank statement import page (`BankPage`): the account,
// the file, the parsed preview, the import and the created documents.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/bank/bank_page/bank_page.dart';
import 'package:oblik/features/sections/recent_documents.dart';

import '../../../harness_core/harness.dart';

class BankPageHarness extends Harness {
  BankPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BankPageHarness>(
    'сторінка «Банк»',
    _isPage,
    BankPageHarness.new,
  );

  static bool _isPage(Widget w) => w is BankPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// «Банківський рахунок».
  FieldHarness get account => field('bankAccount');

  ButtonHarness get chooseFileButton => button(const Key('action-chooseFile'));

  /// The name and size of the chosen file.
  WidgetHarness get fileName =>
      byKey(WidgetHarness.kind, const Key('bank-file-name'));

  /// The local refusal of a file that is not a statement.
  WidgetHarness get fileError =>
      byKey(WidgetHarness.kind, const Key('bank-file-error'));

  /// The header of the statement from the server (IBAN, period, balances).
  WidgetHarness get fileSummary =>
      byKey(WidgetHarness.kind, const Key('bank-file-summary'));

  /// «Рядків: … • Розпізнано: …».
  WidgetHarness get summary =>
      byKey(WidgetHarness.kind, const Key('bank-summary'));

  /// The line of a server check [code] (warnings and errors only).
  WidgetHarness check(String code) =>
      byKey(WidgetHarness.kind, Key('bank-check-$code'));

  /// «Провести створені документи».
  DsCheckboxHarness get postFlag =>
      byKey(DsCheckboxHarness.kind, const Key('bank-post'));

  /// «Створити нових контрагентів» (shown when a new line has no known
  /// counterparty).
  DsCheckboxHarness get createCounterpartiesFlag =>
      byKey(DsCheckboxHarness.kind, const Key('bank-create-counterparties'));

  /// The «новий» mark of the counterparty that the import created for line
  /// [index].
  WidgetHarness newCounterparty(int index) =>
      byKey(WidgetHarness.kind, Key('bank-new-counterparty-$index'));

  /// «Створити документи (Ctrl+Enter)».
  ButtonHarness get importButton => button(const Key('action-import'));

  /// «Вивантажити платежі…» (the file for the client-bank).
  ButtonHarness get exportButton => button(const Key('action-exportPayments'));

  /// «Нова виписка» after an import.
  ButtonHarness get newStatementButton =>
      button(const Key('action-newStatement'));

  /// The latest bank documents shown before a file is chosen.
  WidgetHarness get recentDocuments =>
      first(WidgetHarness.ofType<RecentDocumentsTable>());

  /// The parsed lines of the statement (the first table once parsed).
  DenseTableHarness get preview => first(DenseTableHarness.kind);

  /// The documents created by the import (under the preview).
  DenseTableHarness get created => at(DenseTableHarness.kind, 1);

  /// «⋮» in the account row (the actions without a separate button).
  ActionMoreButtonHarness get moreButton => first(ActionMoreButtonHarness.kind);

  /// The actions of the page.
  ActionHostHarness get actions => first(ActionHostHarness.kind);

  /// The error of `cash.bankStatement.preview` with «Повторити».
  ErrorPanelHarness get parseError => first(ErrorPanelHarness.kind);

  /// A click on «Вибрати файл…».
  Future<void> chooseFile() => chooseFileButton.tap();

  /// Toggles «Провести створені документи».
  Future<void> togglePost() => postFlag.toggle();

  /// Toggles «Створити нових контрагентів».
  Future<void> toggleCreateCounterparties() =>
      createCounterpartiesFlag.toggle();

  /// A click on «Створити документи».
  Future<void> import() => importButton.tap();

  /// Ctrl+O: the file dialog.
  Future<void> chooseFileByKeyboard() => keys.ctrl(LogicalKeyboardKey.keyO);

  /// Ctrl+Enter: create the documents.
  Future<void> importByKeyboard() => keys.submit();

  /// Selects the created document with a cell [text] and opens it (Enter).
  Future<void> openCreated(String text) async {
    await created.rowWithText(text).select();
    await keys.enter();
  }
}
