// Drives the «Регламентована звітність» screen (`RegformsPage`): the grid of
// forms (a card per report, period cells), the module filter, the year
// switcher, the package panel, the submission journal and their dialogs (in the
// overlay). It finds the parts by the page's keys.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/pickers/pickers.dart';
import 'package:oblik/features/regforms/regforms_page/regforms_package_panel.dart';
import 'package:oblik/features/regforms/regforms_page/regforms_page.dart';

import '../../../harness_core/harness.dart';

class RegformsPageHarness extends Harness {
  RegformsPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RegformsPageHarness>(
    'регламентована звітність',
    _isPage,
    RegformsPageHarness.new,
  );

  static bool _isPage(Widget w) => w is RegformsPage;

  PageFrameHarness get frame => first(PageFrameHarness.kind);

  /// The page that did not load: «Немає доступу» with the text of the server
  /// (1007 `FORBIDDEN`) or an error.
  ErrorPanelHarness get errorPanel => first(ErrorPanelHarness.kind);

  /// The card of report [key] (the code of a form, or the shared six
  /// characters of its editions: `J05001`).
  RegFormCardHarness formCard(String key) =>
      byKey(RegFormCardHarness.kind, Key('regforms-form-$key'));

  /// The period cell of the edition [form] for [period] (wire form:
  /// `2026-03`, `2026-H1`, `2026-Y`), wherever its card is.
  WidgetHarness cell(String form, String period) =>
      byKey(WidgetHarness.kind, Key('regforms-cell-$form-$period'));

  /// A click on the cell: the package of that form and period.
  Future<void> openCell(String form, String period) => cell(form, period).tap();

  /// The module filter tab [module] (`vat`, `closing`, `all`).
  WidgetHarness moduleTab(String module) =>
      byKey(WidgetHarness.kind, Key('regforms-module-$module'));

  Future<void> filterModule(String module) => moduleTab(module).tap();

  /// «Форми» / «Журнал подань».
  AppSegmentedHarness get view =>
      byKey(AppSegmentedHarness.kind, const Key('regforms-view'));

  /// «‹» of the year switcher.
  Future<void> previousYear() => button(const Key('regforms-year-prev')).tap();

  /// «Перевірити файл…».
  ButtonHarness get checkFileButton => button(const Key('action-checkFile'));

  /// «Сформувати з документа…» of a per-document form.
  ButtonHarness pickDocumentButton(String form) =>
      button(Key('regforms-pick-$form'));

  /// The document picker of a per-document form (in the overlay).
  RegDocumentPickerHarness get documentPicker => screen.byKey(
    RegDocumentPickerHarness.kind,
    const Key('regforms-doc-picker'),
  );

  /// The package of the open cell.
  RegPackagePanelHarness get package => first(RegPackagePanelHarness.kind);

  /// The submission journal (`?view=journal`).
  RegJournalHarness get journal => first(RegJournalHarness.kind);

  /// The «Перевірити файл…» result dialog (in the overlay).
  RegValidationDialogHarness get validationDialog => screen.byKey(
    RegValidationDialogHarness.kind,
    const Key('regforms-validation'),
  );
}

/// Drives the result of «Перевірити файл…» (`RegValidationDialog`): the file,
/// the form and every problem found («поле: повідомлення»).
class RegValidationDialogHarness extends AppDialogHarness {
  RegValidationDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RegValidationDialogHarness>(
    'перевірка файлу',
    _isDialog,
    RegValidationDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is RegValidationDialog;

  /// The problem lines, as shown.
  List<String> get problems => [
    for (final t in all(WidgetHarness.ofType<SelectableText>()))
      t.widgetAs<SelectableText>().data ?? '',
  ];
}

/// Drives a card of the grid (`regforms-form-<report>`) and its period cells.
class RegFormCardHarness extends Harness {
  RegFormCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RegFormCardHarness>(
    'картка форми',
    _isAny,
    RegFormCardHarness.new,
  );

  static bool _isAny(Widget _) => true;

  /// The period cell of the edition [form] for [period] in this card.
  WidgetHarness cell(String form, String period) =>
      byKey(WidgetHarness.kind, Key('regforms-cell-$form-$period'));

  /// Where the card's text [text] is on screen (its codes, its title).
  Rect textRect(String text) => tester.getRect(inside(find.text(text)).first);

  /// The «Строк подання: …» line of edition [form] (rules set by a day of a
  /// month: the statements filed separately).
  WidgetHarness deadline(String form) =>
      byKey(WidgetHarness.kind, Key('regforms-deadline-$form'));
}

/// The package panel (`RegPackagePanel`): the state of the document, the
/// notes, the commands, the tabs of the files, the check results.
class RegPackagePanelHarness extends Harness {
  RegPackagePanelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RegPackagePanelHarness>(
    'пакет звітності',
    _isPanel,
    RegPackagePanelHarness.new,
  );

  static bool _isPanel(Widget w) => w is RegPackagePanel;

  /// The frame of the panel (`regforms-package`).
  WidgetHarness get frame =>
      byKey(WidgetHarness.kind, const Key('regforms-package'));

  /// The values of the shown file (`regforms-values`).
  WidgetHarness get values =>
      byKey(WidgetHarness.kind, const Key('regforms-values'));

  /// The form lines in the shown file (`grid:regforms.values`).
  WidgetHarness get lines =>
      byKey(WidgetHarness.kind, const Key('regforms-lines'));

  /// The title of table [index] of the shown file (the form's tables in their
  /// order, then the columns without a description).
  WidgetHarness tableTitle(int index) =>
      byKey(WidgetHarness.kind, Key('regforms-table-$index'));

  /// The heading «Реквізити» of the shown file.
  WidgetHarness get requisites =>
      byKey(WidgetHarness.kind, const Key('regforms-requisites'));

  /// The document state switch («Звітний», «Звітний новий»…).
  AppSegmentedHarness get stateSwitch =>
      byKey(AppSegmentedHarness.kind, const Key('regforms-state'));

  Future<void> chooseState(String label) => stateSwitch.select(label);

  /// The parameter [name] of the form (`RegForm.params`).
  FieldHarness param(String name) => field(name);

  /// The tabs of the built package: «Показники», «Перевірка», «XML».
  AppTabBarHarness get tabs =>
      byKey(AppTabBarHarness.kind, const Key('regforms-tabs'));

  /// The note «уже вивантажено — подайте звітний новий».
  WidgetHarness get filedNote =>
      byKey(WidgetHarness.kind, const Key('regforms-filed-note'));

  /// The period line under the title, with the filing deadline.
  WidgetHarness get periodLine =>
      byKey(WidgetHarness.kind, const Key('regforms-package-period'));

  /// To whom the form is filed by the deadline (or why there is none).
  NoticeBannerHarness get deadlineNote =>
      byKey(NoticeBannerHarness.kind, const Key('regforms-deadline-note'));

  /// The warning that the reporting period has not ended (п. 49.18 ПКУ).
  NoticeBannerHarness get periodNotEndedNote =>
      byKey(NoticeBannerHarness.kind, const Key('regforms-period-not-ended'));

  /// The export confirmation «Період ще не закінчився».
  ConfirmDialogHarness get periodNotEndedDialog => screen.byKey(
    ConfirmDialogHarness.kind,
    const Key('regforms-period-not-ended-dialog'),
  );

  /// The warning that the export needs the accountant's confirmation.
  NoticeBannerHarness get confirmNote =>
      byKey(NoticeBannerHarness.kind, const Key('regforms-confirm-note'));

  /// «Вивантажити, попри попередження?» — the confirmation the server asks
  /// for.
  ConfirmDialogHarness get confirmDialog => screen.byKey(
    ConfirmDialogHarness.kind,
    const Key('regforms-confirm-dialog'),
  );

  /// The note after an export.
  WidgetHarness get exportedNote =>
      byKey(WidgetHarness.kind, const Key('regforms-exported-note'));

  /// The tab of file [index] of form [form] (the main file and annexes).
  WidgetHarness fileTab(String form, int index) =>
      byKey(WidgetHarness.kind, Key('regforms-file-$form-$index'));

  Future<void> openFile(String form, int index) => fileTab(form, index).tap();

  ButtonHarness get checkButton => button(const Key('action-check'));

  /// «Відкрити картку» of the remark at [position] that names a card
  /// («Стать невідома» leads to the person card).
  ButtonHarness issueOpenCard(int position) =>
      button(Key('regforms-issue-open-$position'));
  ButtonHarness get exportButton => button(const Key('action-export'));

  /// The marker of a file checked against the XSD.
  WidgetHarness checked(String fileName) =>
      byKey(WidgetHarness.kind, Key('regforms-checked-$fileName'));

  /// The warning about a VAT return changed after filing.
  NoticeBannerHarness get vatFiledBanner =>
      byKey(NoticeBannerHarness.kind, const Key('vat-filed-banner'));

  /// «Звітна нова» of [vatFiledBanner].
  ButtonHarness get vatNewReturnButton => button(const Key('vat-filed-new'));
}

/// Drives the submission journal (`RegJournalView`).
class RegJournalHarness extends Harness {
  RegJournalHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RegJournalHarness>(
    'журнал подань',
    _isJournal,
    RegJournalHarness.new,
  );

  static bool _isJournal(Widget w) => w is RegJournalView;

  /// The list (`regforms-journal`).
  WidgetHarness get list =>
      byKey(WidgetHarness.kind, const Key('regforms-journal'));

  /// «Завантажити файл знову» of submission [id].
  ButtonHarness downloadButton(String id) =>
      button(Key('regforms-journal-download-$id'));

  /// «Квитанція ДПС» of submission [id]: opens its menu.
  Future<MenuHarness> openStatusMenu(String id) async {
    await button(Key('regforms-journal-status-$id')).tap();
    return MenuHarness(tester);
  }

  /// The receipt dialog (in the overlay).
  RegStatusDialogHarness get statusDialog => screen.byKey(
    RegStatusDialogHarness.kind,
    const Key('regforms-status-dialog'),
  );
}

/// The dialog «Прийнято ДПС» / «Не прийнято ДПС»: the note and «Позначити».
class RegStatusDialogHarness extends AppDialogHarness {
  RegStatusDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RegStatusDialogHarness>(
    'квитанція ДПС',
    _isDialog,
    RegStatusDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  FieldHarness get note => field('note');

  ButtonHarness get okButton => button(const Key('regforms-status-save'));
}

/// Drives the document picker of a per-document form: the standard picker
/// (`PickerScaffold`) over the posted documents of the year.
class RegDocumentPickerHarness extends PickerDialogHarness {
  RegDocumentPickerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RegDocumentPickerHarness>(
    'вибір документа',
    _isPicker,
    RegDocumentPickerHarness.new,
  );

  static bool _isPicker(Widget w) => w is PickerScaffold;

  /// The position of document [id] in the list.
  int _positionOf(String id) {
    final rows = table.widgetAs<DenseTable<DocListItem>>().rows;
    final index = rows.indexWhere((d) => d.id == id);
    if (index < 0) {
      throw HarnessFailure('$description: немає документа $id у списку.');
    }
    return index;
  }

  /// Chooses document [id] (a double click on its row).
  Future<void> choose(String id) => chooseRow(_positionOf(id));
}
