/// Which harness covers a widget whose harness is not `<Widget>Harness` (A4
/// rule: every public widget of `lib/core/ui/**`, `lib/shell/**` and every
/// `*Page`/`*Dialog` of `lib/features/**` has a harness used in at least one
/// test). Read by `component_harness_test.dart` and by the self-check script of
/// the refactoring.
///
/// An entry is valid only when the harness really finds or drives that widget
/// (its kind matches it, or it reads the widget as a part).
library;

const componentHarnessMap = <String, String>{
  // ---- zone: ds (lib/core/ui/ds) ----
  // The kinds match `DsCheckboxField` / `DsDropdownField` themselves.
  'DsCheckboxField': 'DsCheckboxHarness',
  'DsDropdownField': 'DsDropdownHarness',
  // `DsRowFieldHarness` reads the row of its `DsRowField` from the scope
  // (`table`, `row`), which `DsFieldRows` puts around each named row.
  'DsFieldRowScope': 'DsRowFieldHarness',
  // `ExplainButtonHarness.tooltip` reads the name `ExplainLabel` gives the
  // «?» under it (explain_mark_test.dart).
  'ExplainLabel': 'ExplainButtonHarness',
  // ---- zone: core/ui and shell ----
  // `TopBarHarness` reads and drives the parts of the frame wherever they
  // stand: on the bar, in the side panel, on the line of the page's title.
  'AppMenuButton': 'TopBarHarness',
  'BaseButton': 'TopBarHarness',
  'DockButton': 'TopBarHarness',
  'FloatsOverDialogs': 'TopBarHarness',
  'LiveStatusIndicator': 'TopBarHarness',
  'OrganizationSelector': 'TopBarHarness',
  'PeriodSelector': 'TopBarHarness',
  'SearchButton': 'TopBarHarness',
  // The room it keeps free is that of `PageToolsHarness.tools`.
  'PageCorner': 'PageToolsHarness',
  // The kind matches `StatusPill` on the bar and `PanelNote` on the side panel.
  'PanelNote': 'WaitingNoticeHarness',
  // The kind matches `AsyncView` and `CompactAsync`.
  'CompactAsync': 'AsyncViewHarness',
  // The kind matches `LoadingIndicator` and `CompactLoading`.
  'LoadingIndicator': 'LoadingHarness',
  'CompactLoading': 'LoadingHarness',
  // `DatePickerKeys` wraps the Material `DatePickerDialog` the kind of
  // `DatePickerHarness` matches; the harness drives its keys and its double
  // click (date_picker_test.dart).
  'DatePickerKeys': 'DatePickerHarness',
  // `DialogTransitionHarness` reads what the scope gives the container: its
  // opacity, scale and slide follow the animation of the route the scope
  // carries (dialog_transition_test.dart).
  'DialogMotionScope': 'DialogTransitionHarness',
  // `AppDialogHarness.fillsWindow` reads the `FillsWindow` the dialog puts
  // around itself (dialog_transition_test.dart, bug_report_dialog_test.dart).
  'FillsWindow': 'AppDialogHarness',
  // A page opens the palette through it: a letter typed on a section page, its
  // Ctrl+F (section_page_test.dart, section_first_test.dart).
  'AppSearch': 'CommandPaletteDialogHarness',
  // The kind matches `FieldEditor` (found by `meta.name`).
  'FieldEditor': 'FieldHarness',
  // `FieldHarness.openItemButton` reads what the scope decides for the
  // reference field under it: «Відкрити» disabled with the reason
  // (proof/access_test.dart).
  'RefAccessScope': 'FieldHarness',
  // `FieldEditorParts.isObscured` reads whether a password field under the
  // scope begins shown (field_editor_test.dart).
  'RevealedPasswords': 'FieldHarness',
  // The kind matches the `Dialog` keyed `picker-dialog` that `PickerScaffold`
  // builds; it reads the search, the list and the buttons of the scaffold.
  'PickerScaffold': 'PickerDialogHarness',
  // ---- zone: documents, catalogs, auth, bases ----
  // The kind matches `LoginPage`; `FirstUserPage` only builds a `LoginPage`.
  'LoginPage': 'LoginHarness',
  'FirstUserPage': 'LoginHarness',
  // The kinds match `CatalogItemForm` / `CatalogListView`, the bodies of
  // these pages.
  'CatalogItemPage': 'CatalogItemHarness',
  'CatalogListPage': 'CatalogListHarness',
  // The kinds match the pages themselves.
  'DocumentFormPage': 'DocumentFormHarness',
  'DocumentJournalPage': 'DocumentJournalHarness',
  // ---- zone: reports and the other features ----
  // The kind matches `ReportViewer`, the body every `ReportViewerPage`
  // builds (a report by code or a saved variant of the builder).
  'ReportViewerPage': 'ReportViewerHarness',
  // The kind matches `ProcessorPage` itself.
  'ProcessorPage': 'ProcessorHarness',
};
