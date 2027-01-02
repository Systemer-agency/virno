// Drives the document journal (`DocumentJournalPage`): the list, its filters
// (status, date mode) and commands, the selected document, «Завантажити ще»,
// the strip «документ поза відбором», the confirmations, and the «Вид
// документа» dialog of «Створити».
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/documents/document_journal_page/document_journal_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import 'repost_dialog/repost_dialog_harness.dart';

export 'create_type_dialog/create_type_dialog_harness.dart';

class DocumentJournalHarness extends Harness {
  DocumentJournalHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DocumentJournalHarness>(
    'журнал документів',
    _isJournal,
    DocumentJournalHarness.new,
  );

  static bool _isJournal(Widget w) => w is DocumentJournalPage;

  /// Counts the builds of the journal from now on (a form opening over it does
  /// not rebuild it).
  static BuildWatch watchBuilds() => BuildWatch(_isJournal);

  PageFrameHarness get page => first(PageFrameHarness.kind);
  String get title => page.title;

  /// The list of documents.
  DenseTableHarness get table => first(DenseTableHarness.kind);

  DsSearchFieldHarness get searchField =>
      byKey(DsSearchFieldHarness.kind, const Key('journal-search'));

  /// «Вид документа» filter.
  DsDropdownHarness get typeFilter =>
      byKey(DsDropdownHarness.kind, const Key('type-filter'));

  /// «Робочий період / Довільний».
  AppSegmentedHarness get dateMode =>
      byKey(AppSegmentedHarness.kind, const Key('journal-date-mode'));

  FieldHarness get from => field('from');
  FieldHarness get to => field('to');

  /// «Період» of the filter (`DsPeriodRangeField`): its ends are [from]
  /// and [to].
  DsPeriodRangeFieldHarness get period => periodField;

  /// The command buttons of the journal (`ActionButtons`).
  ButtonHarness action(String id) => button(Key('action-$id'));

  /// Chooses «Скасувати проведення», which is red and so is in «⋮».
  Future<void> unpost() async => (await moreActions.open()).choose('unpost');

  ButtonHarness get createButton => action('create');
  ButtonHarness get postButton => action('post');
  ButtonHarness get repostButton => action('repost');

  /// The postings panel, if the journal had one under the table (it has
  /// none: the postings are in the form of the document).
  DocumentPanelsHarness get postingsPanel =>
      DocumentPanelsHarness(tester, root, 'панель проводок під журналом');

  /// The strip «документ поза відбором».
  WidgetHarness get outsideStrip =>
      byKey(WidgetHarness.kind, const Key('journal-outside-strip'));

  /// Types into the search and lets the list reload.
  Future<void> search(String text) => searchField.search(text);

  /// Ins in the list: «Створити» (a type dialog when several kinds).
  Future<void> create() => table.insert();

  /// Enter on the selected document: opens it.
  Future<void> openSelected() => table.openSelected();

  /// Double click on the first row with a cell [text].
  Future<void> open(String text) => table.rowWithText(text).open();

  /// The «Вид документа» dialog of «Створити».
  CreateTypeDialogHarness get createTypeDialog => screen.byKey(
    CreateTypeDialogHarness.kind,
    const Key('create-type-dialog'),
  );

  // ---- filters ----------------------------------------------------------

  /// «Відбір»: opens and folds the filters in the window of a phone.
  ButtonHarness get filterToggle => button(JournalFilterBar.toggleKey);

  /// The line beside «Відбір» that says what is chosen.
  String get filterSummary =>
      byKey(WidgetHarness.kind, JournalFilterBar.summaryKey).text;

  /// Whether the filters are shown (open, or a wider window).
  bool get filtersShown => typeFilter.exists;

  /// «Усі / Чернетки / Проведені», the switch without a key (the one that is
  /// not the date mode).
  AppSegmentedHarness get statusFilter => where(
    AppSegmentedHarness.kind,
    (s) => s.labels.contains('Проведені'),
    what: 'відбору за станом',
  );

  /// Chooses the status [label] («Чернетки», «Проведені»).
  Future<void> filterStatus(String label) => statusFilter.select(label);

  /// The segment `journal-mode-<name>` of «Робочий період / Довільний».
  WidgetHarness dateModeSegment(JournalDateMode mode) =>
      byKey(WidgetHarness.kind, Key('journal-mode-${mode.name}'));

  /// The date mode chosen now.
  JournalDateMode get dateModeValue => byKey(
    WidgetHarness.ofType<AppSegmented<JournalDateMode>>(),
    const Key('journal-date-mode'),
  ).widgetAs<AppSegmented<JournalDateMode>>().selected;

  /// Clicks the date mode [mode]; where the line of the filters has no room for
  /// the switch, «Ще фільтри» is opened first.
  Future<void> chooseDateMode(JournalDateMode mode) async {
    if (!dateModeSegment(mode).exists) {
      await button(JournalFilterBar.moreKey).tap();
    }
    await dateModeSegment(mode).tap();
  }

  // ---- the list ---------------------------------------------------------

  DenseTableState<DocListItem> get _tableState =>
      table.stateAs<DenseTableState<DocListItem>>();

  /// The id of the document under the cursor.
  String? get selectedId => _tableState.selectedRow?.id;

  /// The ids of the documents that the journal last marked «just changed», even
  /// after the mark has faded; empty if none yet.
  List<String> get lastMarkedIds => [
    for (final k in _tableState.lastMarkedKeys) '$k',
  ];

  /// Whether the line under the header says the rows are being reloaded.
  bool get reloading => table.reloading;

  /// «Завантажити ще (показано … з …)» under the rows.
  ButtonHarness get loadMoreButton => table.where(
    ButtonHarness.kind,
    (b) => b.label.startsWith('Завантажити ще'),
    what: '«Завантажити ще»',
  );

  /// The header of an icon column, named only by its sort tooltip
  /// («Сортувати за «Стан» (клацання — ↑/↓)»).
  WidgetHarness sortHeaderWithTooltip(String tooltip) => table.child(
    WidgetHarness.kind,
    firstOf(table.inside(tooltipFinder(tooltip))),
    'заголовок з підказкою «$tooltip»',
  );

  // ---- «документ поза відбором» -----------------------------------------

  NoticeBannerHarness get outsideBanner =>
      byKey(NoticeBannerHarness.kind, const Key('journal-outside-strip'));

  /// «Перейти до …» / «Показати».
  ButtonHarness get outsideShowButton =>
      button(const Key('journal-outside-show'));

  /// «Розширити відбір».
  ButtonHarness get outsideWidenButton =>
      button(const Key('journal-outside-widen'));

  // ---- dialogs (in the overlay) -----------------------------------------

  /// «Позначити документ на вилучення?».
  ConfirmDialogHarness get deletionMarkDialog => screen.confirmDialog;

  /// «Розпровести документ?».
  ConfirmDialogHarness get unpostDialog => screen.confirmDialog;

  /// «Перепровести документи за період».
  RepostDialogHarness get repostDialog =>
      screen.byKey(RepostDialogHarness.kind, const Key('repost-dialog'));

  /// «Перепровести за період…» → the dialog.
  Future<RepostDialogHarness> openRepost() async {
    await repostButton.tap();
    return repostDialog;
  }
}

extension DocumentJournalPageApp on TestApp {
  /// Closes the open form the way the form does:
  /// reports [doc] to the journal under it, then pops with it.
  Future<void> closeFormReporting(Document? doc) async {
    final journal = find.byType(DocumentJournalPage, skipOffstage: false);
    final container = ProviderScope.containerOf(journal.evaluate().first);
    container.read(closedDocumentProvider.notifier).report(doc);
    router.pop(doc);
    await screen.settle();
  }
}
