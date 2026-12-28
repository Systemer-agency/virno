// Drives the generic document form (`DocumentFormPage`): the title bar with the
// status and the commands, the header fields by name, the tabular sections, the
// totals and the postings panel; the notes above the header (period, warnings,
// locked period, changed elsewhere), the title lines and the dialogs over the
// form (leave, re-read, version conflict).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/documents/document_form_page/document_form_page.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/form_builder/form_builder.dart';
import 'package:oblik/features/documents/document_status.dart';

import '../../../core/ui/ds/feedback/changed_mark/changed_mark_harness.dart';
import '../../../core/ui/form_grid/form_grid_harness.dart';
import '../../../harness_core/harness.dart';

class DocumentFormHarness extends Harness {
  DocumentFormHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DocumentFormHarness>(
    'форма документа',
    _isForm,
    DocumentFormHarness.new,
  );

  static bool _isForm(Widget w) => w is DocumentFormPage;

  // ---- title bar --------------------------------------------------------

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// The title: the document kind, « *» when there are unsaved changes,
  /// «(новий)» for a new one.
  String get title => page.title;

  /// «РН-000012 від 15.03.2026».
  String? get subtitle => page.subtitle;

  /// Whether the title shows the unsaved-changes mark « *».
  bool get isDirty => title.endsWith(' *');

  /// The status in the title bar («Проведено», «Чернетка», «Позначено на
  /// вилучення»): a pill of its tone (`DsShape.statusPills`).
  DocStatusBadgeHarness get status => page.first(DocStatusBadgeHarness.kind);

  // The action buttons of the model (`ActionButtons`: the button of a command
  // has the key `action-<id>`).

  /// The single main button. For a type that is posted it is «Провести ▾»: its
  /// main part runs «Провести і закрити» (`post`), or «Провести» (`postStay`)
  /// with «Після проведення лишатися в документі». For a type that is not
  /// posted it is «Записати і закрити ▾» (`saveAndClose`). The menu:
  /// [openMainMenu].
  SplitButtonHarness get mainButton => where(
    SplitButtonHarness.kind,
    (b) => _mainIds.contains(keyName(b.mainKey)),
    what: '«Провести ▾» / «Записати і закрити ▾»',
  );

  static const _mainIds = {
    'action-post',
    'action-postStay',
    'action-saveAndClose',
  };

  /// Whether the title bar has the main button (it has none when the strip over
  /// the form explains why nothing can be saved, such as a closed period).
  bool get hasMainButton =>
      all(SplitButtonHarness.kind)
          .any((b) => _mainIds.contains(keyName(b.mainKey)));

  /// Opens the menu of the main button: «Провести і закрити», «Провести» (the
  /// entry that the main part runs is bold: `action-<id>-entry`), «Записати»
  /// (`action-edit`).
  Future<MenuHarness> openMainMenu() => mainButton.openMenu();

  /// Opens the menu of the main button and returns the entry of action [id]
  /// (`edit`, `post`, `postStay`); the main one is `action-<id>-entry`.
  Future<ButtonHarness> mainEntry(String id) async =>
      (await openMainMenu()).item(Key('action-$id'));

  /// Chooses «Записати» in the menu of the main button.
  Future<void> saveFromMenu() async => (await mainEntry('edit')).tap();

  /// The menu of the main button → «Провести» that keeps the form open,
  /// when the main part runs «Провести і закрити».
  Future<void> postStayFromMenu() async => (await mainEntry('postStay')).tap();

  /// The main part of «Провести ▾» when it posts and closes the form (`post`,
  /// with the setting off): «Провести», with the tooltip «Провести і закрити
  /// (Ctrl+Enter)». With the setting on, it is a menu entry.
  ButtonHarness get postButton =>
      byKey(ButtonHarness.kind, const Key('action-post'));

  /// The main part of «Провести ▾» when it keeps the form open
  /// (`postStay`, the setting on). Without the setting it is an entry of
  /// the menu ([postStayFromMenu]).
  ButtonHarness get postStayButton =>
      byKey(ButtonHarness.kind, const Key('action-postStay'));

  /// «Скасувати проведення» (`unpost`), which asks for confirmation first.
  DangerButtonHarness get unpostButton =>
      byKey(DangerButtonHarness.kind, const Key('action-unpost'));
  SplitButtonHarness get printButton =>
      byKey(SplitButtonHarness.kind, const Key('doc-print'));
  ToolbarIconButtonHarness get moreButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('more-actions'));
  ToolbarIconButtonHarness get backButton => page.backButton;

  /// The button of the module command [method] (`fuel.waybill.fill`).
  ButtonHarness command(String method) =>
      byKey(ButtonHarness.kind, Key('action-$method'));

  // ---- header -----------------------------------------------------------

  /// «Номер» (empty for a new document: the server numbers it).
  FieldHarness get number => field('number');

  FieldHarness get date => field('date');
  FieldHarness get comment => field('comment');

  /// The boxes of the header fields and of «Коментар», as drawn: a value of the
  /// read view has none.
  List<InputDecoration> get boxes => [
    for (final e in inside(find.byType(InputDecorator)).evaluate())
      (e.widget as InputDecorator).decoration,
  ];

  // The header fields: `field(name)` of [FieldLookup].

  /// Counts builds of the header (`FormBuilder`) from now on, even before the
  /// form exists: a response that only a button or a menu needs does not
  /// rebuild it.
  static BuildWatch watchHeaderBuilds() => BuildWatch((w) => w is FormBuilder);

  // ---- notes and banners ------------------------------------------------

  /// The first banner of the form (an error of an action, a note).
  NoticeBannerHarness get banner => first(NoticeBannerHarness.kind);

  /// The texts of the form's banners (the strips over the header and any
  /// others), top to bottom.
  List<String> get bannerTexts => [
    for (final b in all(NoticeBannerHarness.kind)) b.message,
  ];

  /// The error banner of the last save (`FormErrorNote`): the counter and
  /// «Наступна помилка».
  FormErrorNoteHarness get errorNote => first(FormErrorNoteHarness.kind);

  /// The flash over the header field [name] (`FormBuilderState.showError`).
  DsAttentionFlashHarness flashOf(String name) => child(
    DsAttentionFlashHarness.kind,
    find.ancestor(
      of: find.byKey(ValueKey('field:$name')),
      matching: find.byType(DsAttentionFlash),
    ),
    'над полем «$name»',
  );

  /// F8 / Shift+F8: the next / previous place of the errors.
  Future<void> nextError() => press(LogicalKeyboardKey.f8);
  Future<void> previousError() => shift(LogicalKeyboardKey.f8);

  /// The labels of the title bar buttons, in order.
  List<String> get toolbarLabels => first(ActionButtonsHarness.kind).labels;

  /// The document loading error (with «Повторити»).
  ErrorPanelHarness get loadError => first(ErrorPanelHarness.kind);

  // ---- tabular sections -------------------------------------------------

  /// The tab strip of the tabular sections (tabs `table-tab-<name>`).
  AppTabBarHarness get tableTabs => where(
    AppTabBarHarness.kind,
    (b) => b.tabKeys.any(
      (k) => k is ValueKey<String> && k.value.startsWith('table-tab-'),
    ),
    what: 'табличних частин',
  );

  /// The tab of the table [name] («Товари (1)»).
  WidgetHarness tableTab(String name) =>
      byKey(WidgetHarness.kind, Key('table-tab-$name'));

  /// The grid of the table shown; given [name], fails unless that table is the
  /// one shown.
  TableSectionGridHarness table([String? name]) {
    final grid = first(TableSectionGridHarness.kind);
    if (name == null || !grid.exists || grid.tableName == name) return grid;
    throw HarnessFailure(
      '$description: показано табличну частину «${grid.tableName}», '
      'а не «$name». Відкрийте її: showTable(\'$name\').',
    );
  }

  /// Clicks the tab of the table [name].
  Future<void> showTable(String name) => tableTab(name).tap();

  /// «Додати рядок (Ins)» of the table toolbar.
  ToolbarIconButtonHarness get addRowButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('row-add'));

  /// «Скопіювати рядок (F9)».
  ToolbarIconButtonHarness get copyRowButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('row-copy'));

  /// «Видалити рядок (Del)».
  ToolbarIconButtonHarness get removeRowButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('row-remove'));

  /// «Перемістити вгору (Ctrl+↑)».
  ToolbarIconButtonHarness get moveRowUpButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('row-up'));

  /// «Перемістити вниз (Ctrl+↓)».
  ToolbarIconButtonHarness get moveRowDownButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('row-down'));

  // ---- totals -----------------------------------------------------------

  /// The total [key] (`total`, `vat`, `amount`) as shown: «1 440,00».
  String total(String key) =>
      byKey(WidgetHarness.kind, Key('total-$key')).value;

  /// The value of the total [key] (its place in the footer).
  WidgetHarness totalBox(String key) =>
      byKey(WidgetHarness.kind, Key('total-$key'));

  /// The label of the total [key].
  String totalLabel(String key) =>
      byKey(WidgetHarness.kind, Key('total-label-$key')).value;

  /// Whether the total [key] is shown.
  bool hasTotal(String key) =>
      byKey(WidgetHarness.kind, Key('total-$key')).exists;

  /// The text of `status:totals.<key>` in the totals strip: its caption and its
  /// value, «Всього\n1 440,00» (what a script reads from the page by that
  /// address).
  String totalFigure(String key) => semanticsTextOf('status:totals.$key');

  /// The total [key] that has its own explanation
  /// (`fieldStates["total:<key>"]`): a Tab stop, where Shift+F1 / Enter opens
  /// the card.
  WidgetHarness explainedTotal(String key) =>
      byKey(WidgetHarness.kind, Key('total-$key-explain-focus'));

  /// Whether the total [key] offers its explanation («?» and Shift+F1).
  bool isTotalExplained(String key) => explainedTotal(key).exists;

  /// «?» beside the total [key] (`action:explain-totals.<key>`).
  ExplainButtonHarness totalExplainButton(String key) =>
      byId(ExplainButtonHarness.kind, 'action:explain-totals.$key');

  /// Presses Shift+F1 on the total [key], which takes the focus first.
  Future<void> explainTotal(String key) async {
    await explainedTotal(key).focus();
    await keys.explain();
  }

  /// The keys of the values in the `status:totals` strip, in order.
  List<String> get totalKeys => [
    for (final id in semanticsIds)
      if (id.startsWith('status:totals.'))
        id.substring('status:totals.'.length),
  ];

  // ---- postings panel ---------------------------------------------------

  DocumentPanelsHarness get panels =>
      DocumentPanelsHarness(tester, root, 'панель проводок під $description');

  // ---- actions ----------------------------------------------------------

  /// Ctrl+S: save.
  Future<void> save() => keys.save();

  /// Ctrl+Enter: post (and close, as the form decides).
  Future<void> post() => keys.post();

  /// Ctrl+Shift+Enter runs «Провести» and keeps the form open.
  Future<void> postAndStay() => keys.postAndStay();

  /// Esc closes the form (asking «Закрити документ?» when there are changes).
  Future<void> close() => keys.escape();

  /// Ctrl+Shift+D: the postings panel.
  Future<void> togglePostings() => keys.togglePostings();

  /// Alt+F: the first module command.
  Future<void> runFirstCommand() => keys.firstCommand();

  /// Opens «⋮» (Інші дії); the menu is on the screen.
  Future<MenuHarness> openMore() async {
    await moreButton.tap();
    return MenuHarness(tester);
  }

  /// «⋮» → the entry with [key] (`doc-copy`, `doc-mark-deleted`,
  /// `open-panel-movements` …).
  Future<void> moreAction(Key key) async {
    final menu = await openMore();
    // A low window (a phone in landscape) scrolls a long menu.
    final entry = menu.item(key);
    await entry.ensureVisible();
    await entry.tap();
  }

  /// «⋮» → «Копіювати».
  Future<void> copy() => moreAction(const Key('doc-copy'));

  /// «⋮» → «Копіювати назву».
  Future<void> copyTitle() => moreAction(const Key('doc-copy-title'));

  /// «⋮» → «Копіювати номер і дату».
  Future<void> copyNumberAndDate() => moreAction(const Key('doc-copy-number'));

  /// «⋮» → «Позначити на вилучення» / «Зняти позначку».
  Future<void> toggleDeletionMark() =>
      moreAction(const Key('doc-mark-deleted'));

  /// «⋮» → «Ввести на підставі» → [type].
  Future<void> enterBasedOn(String type) async {
    final menu = await openMore();
    await menu.choose(const Key('doc-based-on'));
    await menu.choose(Key('based-on-$type'));
  }

  /// «⋮» → the panel tab [panel] (`movements`, `related`, `versions`).
  Future<void> openPanel(String panel) => moreAction(Key('open-panel-$panel'));

  // ---- the split of the form and the panel ---------------------------

  /// The only `SplitPane` of the form (its id: draft or posted layout).
  SplitPaneHarness get split => single(SplitPaneHarness.kind);

  /// Whether the form has a divider (not on a phone: one scroll there).
  bool get hasSplit => has(SplitPaneHarness.kind);

  /// The body of the form: the header, the table parts, the footer and,
  /// on a phone, the strips over the header and the postings panel.
  FormBodyHarness get body => first(FormBodyHarness.kind);

  // ---- title lines --------------------------------------------------------

  /// The `Text` of the title (the document kind) as laid out.
  WidgetHarness get titleText => _pageText(title, 'назва виду');

  /// The `Text` of the number and date line as laid out.
  WidgetHarness get subtitleText => _pageText(subtitle ?? '', 'номер і дата');

  WidgetHarness _pageText(String value, String what) => page.where(
    WidgetHarness.ofType<Text>(),
    (t) => t.value == value,
    what: '«$what»',
  );

  // ---- notes above the header ---------------------------------------------

  /// «Пояснення розрахунків — після запису (Ctrl+S)»: the form has changed
  /// since the save that had the explanations.
  NoticeBannerHarness get explainAfterSaveNote =>
      byKey(NoticeBannerHarness.kind, const Key('explain-after-save'));

  /// «Дата документа поза робочим періодом…» of a new document.
  NoticeBannerHarness get periodNote =>
      byKey(NoticeBannerHarness.kind, const Key('period-note'));

  /// «Перейти до …» of the period note.
  ButtonHarness get periodNoteSwitch => button(const Key('period-note-switch'));

  /// The warnings of the saved document: a banner a notice (its message,
  /// why and what to do), the first with «Ще N» of several.
  ServerNoticesHarness get warnings =>
      byKey(ServerNoticesHarness.kind, const Key('doc-warnings'));

  /// «Ще N» / «Згорнути» of the warnings.
  ButtonHarness get warningsMore => button(const Key('doc-warnings-more'));

  /// «Збережене значення пошкоджено…» of a damaged document.
  NoticeBannerHarness get damagedNote =>
      byKey(NoticeBannerHarness.kind, const Key('document-damaged'));

  /// «Документ … лише для перегляду: дата заборони змін …».
  NoticeBannerHarness get lockedNote =>
      byKey(NoticeBannerHarness.kind, const Key('locked-period-note'));

  /// «Немає права «Зміна» …»: the document is read-only because the user has no
  /// right to change it (`fieldStates[""].cause: ACCESS`). It is a separate
  /// strip, not [lockedNote].
  NoticeBannerHarness get noRightNote =>
      byKey(NoticeBannerHarness.kind, const Key('no-right-note'));

  /// «Немає доступу. …» after the roles of the user changed: the text of
  /// the server and, with typed changes, that a save is refused.
  NoticeBannerHarness get accessLostNote =>
      byKey(NoticeBannerHarness.kind, const Key('access-lost'));

  /// «Немає доступу» in place of the form: the roles took the unchanged
  /// document away.
  ErrorPanelHarness get noAccessPanel => first(ErrorPanelHarness.kind);

  /// «Документ змінено на сервері…» with «Оновити».
  NoticeBannerHarness get staleNote =>
      byKey(NoticeBannerHarness.kind, const Key('doc-stale-note'));

  /// «Оновити» of the stale note.
  ButtonHarness get reloadButton => button(const Key('doc-reload'));

  // ---- the changes of a module -------------------------------------

  /// «Помічник заповнив 2 поля» with «Повернути, як було».
  NoticeBannerHarness get assistedNote =>
      byKey(NoticeBannerHarness.kind, const Key('assisted-note'));

  /// «Повернути, як було (Ctrl+Z)» of [assistedNote].
  ButtonHarness get assistedUndoButton => button(const Key('assisted-undo'));

  /// The steady «changed here» mark over the header field [name] (`comment`:
  /// over «Коментар» under the table parts).
  DsChangedMarkHarness markOf(String name) => child(
    DsChangedMarkHarness.kind,
    find.ancestor(
      of: name == 'comment'
          ? find.byWidgetPredicate(
              (w) =>
                  w.key is ValueKey<String> &&
                  (w.key! as ValueKey<String>).value.startsWith(
                    'header:comment:',
                  ),
            )
          : find.byKey(ValueKey('field:$name')),
      matching: find.byType(DsChangedMark),
    ),
    'над полем «$name»',
  );

  /// The names of the header fields (and `comment`) marked «changed here».
  List<String> markedFields(List<String> names) => [
    for (final n in names)
      if (markOf(n).isMarked) n,
  ];

  // ---- dialogs over the form ---------------------------------------------

  /// «Закрити документ?» (keys `doc-leave-…`).
  UnsavedChangesDialogHarness get leaveDialog =>
      screen.unsavedDialog(prefix: 'doc-leave');

  /// «Перечитати документ?» of F5 on a changed form.
  ConfirmDialogHarness get reloadConfirm =>
      screen.byKey(ConfirmDialogHarness.kind, const Key('doc-reload-confirm'));

  /// «Документ змінив інший користувач» (a version conflict on save).
  AppDialogHarness get conflictDialog =>
      screen.byKey(AppDialogHarness.kind, const Key('conflict-dialog'));

  // ---- keys ----------------------------------------------------------------

  /// F5: re-read the document.
  Future<void> reload() => keys.press(LogicalKeyboardKey.f5);
}

/// Drives `DocStatusBadge`, the status of a document, however it looks (a badge
/// or a pill, depending on the theme).
class DocStatusBadgeHarness extends Harness {
  DocStatusBadgeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DocStatusBadgeHarness>(
    'стан документа',
    _isStatus,
    DocStatusBadgeHarness.new,
  );

  static bool _isStatus(Widget w) => w is DocStatusBadge;

  StatusLook get _look {
    final w = widgetAs<DocStatusBadge>();
    return docStatusLook(
      w.status,
      deletionMark: w.deletionMark,
      postable: w.postable,
    );
  }

  /// «Проведено», «Чернетка», «Записано», «Позначено на вилучення».
  String get label => _look.label;

  StatusTone get tone => _look.tone;

  /// Whether it is drawn as a filled pill («virno»).
  bool get isPill => exists && has(StatusPillHarness.kind);
}
