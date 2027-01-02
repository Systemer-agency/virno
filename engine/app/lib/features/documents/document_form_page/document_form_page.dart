import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/api/ledger_api.dart';
import '../../../core/diagnostics/client_diagnostics.dart';
import '../../../core/diagnostics/page_context_state.dart';
import '../../../core/prepared_forms.dart';
import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/period_lock.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/screen_edits.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_target/action_target.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/actions/entry_menu_button/entry_menu_button.dart';
import '../../../core/ui/actions/page_back_keys/menu_route_layers.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/editor_pause.dart';
import '../../../core/ui/outcome_tone.dart';
import '../../../core/ui/typed_ahead.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/ui/form_error_note/form_error_note.dart';
import '../../../core/ui/form_grid/form_grid.dart';
import '../../../core/ui/input_mode/input_mode.dart';
import '../../../core/ui/matrix_grid/matrix_grid.dart';
import '../../../core/ui/page_frame/keep_clear.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/page_transition/page_transition.dart';
import '../../../core/ui/split_pane/split_pane.dart';
import '../../../core/ui/unload_guard.dart';
import '../../../core/ui_prefs.dart';
import '../../../core/validation/error_stops.dart';
import '../../../core/validation/form_validation.dart';
import '../../../core/validation/validation_errors.dart';
import '../../../shell/place_actions/place_actions.dart';
import '../../../shell/routes.dart';
import '../../../shell/screen_context.dart' show ScreenObject;
import '../../help/help_link.dart';
import '../../help/help_source.dart';
import '../../print/print_actions.dart';
import '../../print/print_button.dart';
import '../../sections/section_page/recent_block/recent_visits.dart';
import '../../sections/sections_provider.dart';
import '../../users/others_changes.dart';
import '../../users/presence.dart';
import '../analytics_grid_source.dart';
import '../document_conflict.dart';
import '../document_dialogs/document_dialogs.dart';
import '../document_editor.dart';
import '../document_extensions.dart';
import '../document_screen_edits.dart';
import '../document_slots.dart';
import '../document_status.dart';
import '../document_totals.dart';
import '../prepared_document.dart';
import '../period_note.dart';
import '../../../core/ui/form_builder/form_focus_place.dart';
import '../table_section_grid.dart';
import '../table_grid_source.dart';
import 'document_panels/document_panels.dart';

export '../../../core/ui/form_builder/form_focus_place.dart';

part 'based_on_flow.dart';
part 'document_actions.dart';
part 'document_header.dart';
part 'document_leave.dart';
part 'document_more_menu.dart';
part 'document_notes.dart';
part 'document_postings.dart';
part 'document_tables.dart';

/// «Ввести на підставі» entries of a saved document (`doc.basedOnOption.list`),
/// reloaded after every save / post. `null` when the server cannot answer
/// (an older server): the form falls back to the static list of
/// `DocumentTypeMeta.basedOn`.
final basedOnOptionsProvider = FutureProvider.autoDispose
    .family<List<BasedOnOption>?, PanelKey>((ref, key) async {
      try {
        return await ref.watch(apiProvider).docBasedOnOptions(key.id);
      } on Object {
        return null;
      }
    });

/// Id of the divider between the document and the postings panel; one
/// state for all document types.
const docFormSplitId = 'docForm.bottom';

/// Divider of a document without postings yet (new, a draft, a type that
/// is not posted): its panel only says how to get them, so it is low and
/// the tabular section keeps the height (≥ 4 rows at 1280×700).
/// Posting switches to [docFormSplitId]; each keeps its own height.
const docFormDraftSplitId = 'docForm.bottom.draft';

/// The divider of a document of a type that is never posted (a customer invoice
/// for payment, an order). Its panel has no postings to wait for: it holds
/// «Пов'язані документи», «Файли» and «Версії», and the tree of the related
/// documents needs room, at least five of its rows at 1280×700 (the whole area
/// of the window for these types). The low divider stays for the drafts of the
/// types that are posted.
const docFormUnpostedSplitId = 'docForm.bottom.unposted';

/// The divider of a document of a type that is posted but never has an entry or
/// a movement (`DocumentTypeMeta.movements` NONE: a declaration of the single
/// tax, an order on staff, a schedule). Its panel «Дт/Кт» would only say so, so
/// it stays folded to its tabs until the user opens it, and the table part
/// takes the height of the window (under an empty panel the declaration would
/// show 3 of its 31 rows at 1280×700).
const docFormNoRecordsSplitId = 'docForm.bottom.none';

/// Returns the divider for [doc] of the type [meta]; each divider keeps its own
/// height.
String docFormSplitIdOf(Document? doc, DocumentTypeMeta? meta) =>
    meta != null && !meta.postable
    ? docFormUnpostedSplitId
    : meta != null && meta.movements == TypeMovements.none
    ? docFormNoRecordsSplitId
    : doc != null && doc.isPosted
    ? docFormSplitId
    : docFormDraftSplitId;

/// The generic document form built from [DocumentTypeMeta].
///
/// Opens an existing document with [id], or creates a new one with [type]
/// (optionally [basedOn] another document); [initial] passes an already fetched
/// document (e.g. a copy or the result of the first save). The `extra` of the
/// address a new document gets with its first save holds the saved document and
/// where the keyboard was in the form. The form at that address is a new page,
/// and the keyboard stays where it was, in the same field or cell.
@immutable
class SavedDocumentRoute {
  const SavedDocumentRoute(
    this.doc, {
    this.focus,
    this.prepared,
    this.showPostings = false,
  });

  final Document doc;
  final FormFocusPlace? focus;

  /// The first save was «Провести» that keeps the form open: the
  /// page of the posted document opens its postings panel.
  final bool showPostings;

  /// The form was opened with an initial body: the page of the saved
  /// document goes on reporting what becomes of it.
  final PreparedFormSession? prepared;
}

class DocumentFormPage extends ConsumerStatefulWidget {
  const DocumentFormPage({
    super.key,
    this.id,
    this.type,
    this.basedOn,
    this.initial,
    this.leaveKey,
    this.focus,
    this.draft,
    this.prepared,
    this.showPostings = false,
  }) : assert(id != null || type != null || initial != null);

  final String? id;
  final String? type;
  final String? basedOn;
  final Document? initial;

  /// The one-time key of the initial body of a new document ([PreparedForms]):
  /// the form starts from that body and asks `doc.recalculate` immediately. If
  /// the key is gone (the page was reloaded), an ordinary empty form opens.
  final String? draft;

  /// The page of a document saved from a form opened with an initial body
  /// ([SavedDocumentRoute.prepared]).
  final PreparedFormSession? prepared;

  /// Where the keyboard goes once the form is shown: the place it was in
  /// before the first save gave the document its own address.
  final FormFocusPlace? focus;

  /// The page of a new document just posted by «Провести» that keeps the
  /// form open ([SavedDocumentRoute.showPostings]): the postings panel
  /// opens once the form is shown.
  final bool showPostings;

  /// `pageKey` of the route that shows the form: its `onExit` asks the form
  /// before the side menu, Ctrl+K or a link take it away ([LeaveGuards]).
  final LocalKey? leaveKey;

  @override
  ConsumerState<DocumentFormPage> createState() => _DocumentFormPageState();
}

class _DocumentFormPageState extends ConsumerState<DocumentFormPage>
    with
        PrintingState<DocumentFormPage>,
        PageEntrance<DocumentFormPage>,
        PageContextState<DocumentFormPage> {
  DocumentEditor? _editor;
  Object? _initError;
  int _tableIndex = 0;
  final _gridKeys = <String, GlobalKey<TableSectionGridState>>{};

  /// The layout of each table part (`GridLayout`: a table or cards), kept on
  /// the device under its name. The form lays out the part's box by it; on a
  /// phone the cards are in the single scroll of the form.
  final _layoutChoices = <String, GridLayoutChoice>{};

  /// The keys of the matrices by table part, with the generation of the
  /// document each was made for: a reload gets a new key, so its matrix
  /// starts afresh.
  final _matrixKeys = <String, (int, GlobalKey<MatrixGridState>)>{};

  /// The types of the «Аналітика» blocks of the document on its date
  /// ([_analyticsOf]), that is, the fields its blocks show.
  AnalyticsBlocks _blocks = AnalyticsBlocks.none;
  List<AnalyticsField>? _blocksFrom;

  /// The names of the block values (id → name) that the form knows in this
  /// build ([_blockNamesOf]).
  Map<String, String> _blockNames = const {};

  /// Selected tab of the postings panel (`docForm.panelTab.<type>`).
  String? _panelTab;

  /// The postings panel is collapsed to its header (`split.docForm.bottom`).
  bool _panelCollapsed = false;

  /// The height of the form footer (the comment and the totals) from the last
  /// layout; `null` while it is no taller than [_footerInSight].
  double? _footerHeight;

  /// The height, from the last layout, of the grid header of the table part
  /// shown (for a matrix, of everything but the rows:
  /// `MatrixGrid.onChromeHeight`); `null` means one line
  /// ([DsGridSize.header]).
  double? _gridHeader;

  /// «Залишити» of the strip «Дата документа … поза робочим періодом».
  bool _periodNoteDismissed = false;

  final _splitKey = GlobalKey<SplitPaneState>(debugLabel: docFormSplitId);

  /// The postings panel in the single scroll of a phone (FormBody.flowsIn):
  /// «Результат проведення» in «⋮» and Ctrl+Shift+D scroll to it.
  final _flowPostingsKey = GlobalKey(debugLabel: 'document-postings-flow');

  /// The host of the form's actions; «⋮» runs its entries through it.
  final _hostKey = GlobalKey<ActionHostState>(debugLabel: 'document-actions');

  /// The header; a new one for every new version of the document
  /// ([DocumentEditor.generation]).
  var _headerKey = GlobalKey<FormBuilderState>();
  int? _headerGeneration;

  /// The divider shown now ([docFormSplitIdOf] of the document).
  String? _splitId;
  final _panelScope = FocusScopeNode(debugLabel: 'document-panel');

  /// The form's own scope, below its keys (Ctrl+S, Ctrl+Enter, Esc).
  final _scope = FocusScopeNode(debugLabel: 'document-form');

  /// The route of the form and the focus node of its navigator
  /// ([_keepFocus]).
  ModalRoute<Object?>? _route;
  FocusNode? _navigatorFocus;
  final _panelFocus = FocusNode(debugLabel: 'document-panel-table');

  /// «Коментар» under the table parts ([_focusPlace]).
  final _commentFocus = FocusNode(debugLabel: 'document-comment');

  /// The error banner of the last action ([FormErrorNote]): the keyboard goes
  /// there for an error that no field holds. The key gives its place, so that a
  /// phone form can scroll to it.
  final _errorNoteFocus = FocusNode(debugLabel: 'document-errors');
  final _errorNoteKey = GlobalKey(debugLabel: 'document-errors');

  /// The number of flashes requested for the banner ([FormErrorNote.pulse]).
  int _errorNotePulse = 0;

  /// The place of the errors that the form went to last ([ErrorStops.stops]);
  /// «Наступна помилка» (F8) continues from it.
  int? _errorAt;
  final _unloadGuard = UnloadGuard();

  /// Set once the user agreed to close the form (or there was nothing to keep),
  /// so the route's `onExit` that follows the pop must not ask again.
  bool _leaving = false;

  /// The form's own close (Ctrl+Enter after posting, «←», Esc) was agreed, but
  /// its pop or `go` has not reached the route's `onExit` yet.
  bool _closing = false;

  /// «Закрити документ?», open once at a time ([LeaveQuestion]).
  final _leaveQuestion = LeaveQuestion();

  /// Set if the form was opened with an initial body
  /// ([DocumentFormPage.draft]); it reports what becomes of the form to whoever
  /// put the body.
  PreparedFormSession? _prepared;

  /// The first save gave the document its address: the page there reports
  /// on, this one does not close the session.
  bool _handedOver = false;

  /// The form has been built once ([PageEntrance.pageEntered]).
  bool _shown = false;

  /// The parts of the initial body that the type does not have
  /// ([preparedDocumentParts]), shown in a strip over the form until the user
  /// closes it.
  List<String> _notAccepted = const [];

  @override
  void initState() {
    super.initState();
    _prepared =
        widget.prepared ??
        switch (widget.draft) {
          final String key when widget.id == null =>
            ref
                .read(preparedFormsProvider)
                .claim(key, PreparedFormKind.document),
          _ => null,
        };
    if (widget.leaveKey case final key?) {
      LeaveGuards.register(key, _onRouteExit);
    }
    FocusManager.instance.addListener(_keepFocus);
    unawaited(_init());
  }

  /// The open document, as it is now: for a bug report and the screen
  /// context of the modules.
  @override
  PageContext? get pageContext {
    final e = _editor;
    final doc = e?.doc;
    if (e == null || doc == null) return null;
    return PageContext(
      kind: 'document',
      title: '${e.meta.label} ${doc.number ?? '(новий)'}',
      data: {...doc.toJson(), 'unsavedChanges': e.dirty},
      applyEdits: _applyScreenEdits,
      focusField: _focusScreenField,
    );
  }

  /// Puts the keyboard into the field at [path] for a module
  /// (`ScreenContextReader.focusField`), the way «Наступна помилка» (F8) goes
  /// to a place: a header field glides into view and flashes, a cell opens its
  /// tab and row (a phone expands the card of the row), and «Коментар» is under
  /// the table parts.
  ScreenFocusCode _focusScreenField(String path) {
    final e = _editor;
    final doc = e?.doc;
    if (e == null || doc == null || !mounted) return ScreenFocusCode.closed;
    final place = ValidationErrors.placeOf(path, form: ValidationForm.document);
    final stop = ErrorStops.stopOf(place, _orderOf(e));
    switch (stop) {
      case FieldStop(:final field):
        final comment =
            e.meta.fieldByRole(FieldRole.comment)?.name ?? 'comment';
        if (field == comment) {
          _goToError(e, stop);
        } else if (!(_headerKey.currentState?.showError(field) ?? false)) {
          return ScreenFocusCode.unknownPath;
        }
      case CellStop(:final table, :final row, :final column):
        if (place.column != null && column == null) {
          return ScreenFocusCode.unknownPath;
        }
        if (row != null && row >= doc.rows(table).length) {
          return ScreenFocusCode.unknownPath;
        }
        _goToError(e, stop);
      case BannerStop() || null:
        return ScreenFocusCode.unknownPath;
    }
    return ScreenFocusCode.focused;
  }

  /// Puts a module's changes into this document as if typed
  /// (`ScreenContextReader.applyEdits`): all or nothing, without saving.
  Future<ScreenEditResult> _applyScreenEdits(ScreenEdits edits) async {
    final e = _editor;
    if (e == null || !mounted) {
      return ScreenEditResult.whole(
        ScreenEditCode.otherForm,
        'На екрані інша форма — запитайте ще раз',
      );
    }
    final doc = e.doc;
    return applyDocumentEdits(
      e,
      edits,
      typing: _typingNow,
      // Uses the same read-only condition of the whole form as [_buildEditor].
      readOnly:
          e.meta.system ||
          (doc?.fieldStates.stateOf('').isReadOnly ?? false) ||
          e.accessLost != null,
      stampNow: () => switch (mounted ? pageContext : null) {
        final page? => ScreenObject.ofPage(page)?.stamp,
        null => null,
      },
      accounts: ref.read(accountsProvider).value ?? const {},
      kinds: ref.read(subcontoKindsProvider).value ?? const {},
    );
  }

  /// The header fields (and `number`, `date`, `comment`) that were typed into
  /// and not left yet: such a field holds its text and puts it into the
  /// document when left (also after a panel: `core/ui/editor_pause.dart`). They
  /// are kept by the [DocumentEditor.generation] they were typed in.
  final _typing = <String>{};
  int _typingGeneration = 0;

  /// A header field reported a value ([commit]: the field was left).
  void _noteTyping(String name, {required bool commit}) {
    final generation = _editor?.generation ?? 0;
    if (generation != _typingGeneration) {
      _typing.clear();
      _typingGeneration = generation;
    }
    commit ? _typing.remove(name) : _typing.add(name);
  }

  /// The paths of the values being typed now: the fields of [_typing], the
  /// fields whose editors hold typed text (including a search typed into a
  /// reference field, which reports no value) and the cell that a grid is
  /// editing.
  Set<String> _typingNow() => {
    if (_typingGeneration == (_editor?.generation ?? 0)) ..._typing,
    ...?_headerKey.currentState?.typingFields,
    if (EditorPause.typingUnder(_commentFocus)) 'comment',
    for (final key in _gridKeys.values) ?key.currentState?.editingPath,
  };

  /// «Повернути, як було» (Ctrl+Z): restores the form as it was before the last
  /// change of a module. In a text field it works only in a field of the form
  /// with nothing typed into it since (the panel puts the cursor into the field
  /// it filled, with its text selected). A field typed into, a search of a
  /// reference, a cell being edited and a separate text field undo their own
  /// typing.
  KeyEventResult _onUndoKey(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final hw = HardwareKeyboard.instance;
    final z =
        event.logicalKey == LogicalKeyboardKey.keyZ ||
        event.physicalKey == PhysicalKeyboardKey.keyZ;
    if (!z ||
        !AppCommands.primaryHeld ||
        hw.isShiftPressed ||
        hw.isAltPressed) {
      return KeyEventResult.ignored;
    }
    final e = _editor;
    if (e == null || !e.canUndoAssisted) return KeyEventResult.ignored;
    // A text field with its own typing undoes it. A user's edit after the
    // change removes the offer by itself, but a search or a value not yet
    // reported does not.
    if (focusInText()) {
      final focus = FocusManager.instance.primaryFocus;
      if (focus == null || !EditorPause.untypedAt(focus)) {
        return KeyEventResult.ignored;
      }
    }
    e.undoAssisted();
    return KeyEventResult.handled;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
    _navigatorFocus = Navigator.maybeOf(context)?.focusNode;
  }

  @override
  void dispose() {
    if (widget.leaveKey case final key?) {
      LeaveGuards.unregister(key, _onRouteExit);
    }
    FocusManager.instance.removeListener(_keepFocus);
    if (!_handedOver) _prepared?.close();
    _unloadGuard.dispose();
    _editor?.removeListener(_onEditorChanged);
    _editor?.dispose();
    for (final c in _layoutChoices.values) {
      c.dispose();
    }
    _panelScope.dispose();
    _panelFocus.dispose();
    _commentFocus.dispose();
    _errorNoteFocus.dispose();
    _scope.dispose();
    super.dispose();
  }

  /// Keeps the keyboard in the form while it is the current page.
  ///
  /// An address typed in the browser or its history (from a catalog to
  /// `#/documents/<id>`) builds the journal below the form in one go. The
  /// journal loads after the form, and its table's autofocus would take the
  /// focus into that hidden page, so Ctrl+S, Ctrl+Enter and Esc would not reach
  /// the form. Focus that lands in another page of the same navigator (or on a
  /// page's own scope, above the shortcuts) is brought back; the shell around
  /// the pages and dialogs keep theirs. This is the same guard as the catalog
  /// card's (`catalog_item_page.dart`).
  void _keepFocus() {
    if (!mounted || _leaving || _scope.hasFocus) return;
    // Before the document is loaded the scope is not in the tree yet.
    if (_scope.context == null) return;
    final focus = FocusManager.instance.primaryFocus;
    final route = _route;
    final navigator = _navigatorFocus;
    if (focus == null || route == null || navigator == null) return;
    if (!route.isCurrent || !route.isActive) return;
    if (focus != navigator && !focus.ancestors.contains(navigator)) return;
    _scope.requestFocus();
  }

  /// Makes the browser ask before a reload or a tab close while the form has
  /// unsaved changes.
  void _onEditorChanged() {
    final e = _editor;
    _unloadGuard.active = e != null && e.dirty && !e.meta.system;
    // Saved, posted, typed into: the editor changes without a `setState`.
    pageContextChanged();
  }

  /// The fields the server cleared or filled: a snack of their notices,
  /// each whole in one line (the message, why and what to do).
  void _showChoiceNotices(List<ServerNotice> notices) {
    if (!mounted || notices.isEmpty) return;
    showInfoSnack(context, [for (final n in notices) n.line].join('\n'));
  }

  /// A document opens on its first tabular section that has rows.
  static int _firstTableWithRows(DocumentEditor e) {
    final doc = e.doc;
    if (doc == null) return 0;
    final tables = e.tables;
    for (var i = 0; i < tables.length; i++) {
      if (doc.rows(tables[i].name).isNotEmpty) return i;
    }
    return 0;
  }

  Future<void> _init() async {
    setState(() => _initError = null);
    try {
      final api = ref.read(apiProvider);
      final types = await ref.read(documentTypesProvider.future);
      if (!mounted) return;
      DocumentTypeMeta find(String code) => types.firstWhere(
        (t) => t.code == code,
        orElse: () => throw FormatException('Невідомий вид документа «$code»'),
      );
      final initial = widget.initial;
      DocumentEditor editor;
      if (initial != null && (widget.id == null || initial.id == widget.id)) {
        editor = DocumentEditor(api: api, meta: find(initial.type))
          ..open(initial);
      } else if (widget.id != null) {
        // The print forms, the files and «Ввести на підставі» need only the id,
        // so they are requested together with the document, not after it.
        api.formCompanionsAhead(widget.id!);
        final doc = await api.docGet(widget.id!);
        editor = DocumentEditor(api: api, meta: find(doc.type))..open(doc);
      } else if (_prepared case final prepared?
          when !prepared.saved && widget.basedOn == null) {
        editor = await _openPrepared(api, find(widget.type!), prepared);
      } else {
        final meta = find(widget.type!);
        final org = await ref.read(activeOrganizationFutureProvider);
        if (!mounted) return;
        if (org?.id == null) {
          throw const UserError('Спершу оберіть або створіть організацію');
        }
        editor = DocumentEditor(api: api, meta: meta);
        await editor.loadNew(
          org: org!.id!,
          basedOn: widget.basedOn,
          // The opening balances of the assets: on the date of the opening
          // balances, not in the working period.
          date: widget.basedOn == null
              ? openingDraftDate(meta, org) ?? (await _draftDate(org.id!)).date
              : (await _draftDate(org.id!)).date,
        );
        if (editor.loadError != null) throw editor.loadError!;
      }
      // If the form is gone by the time the document arrives, it reads nothing
      // more, because [_accountsLoaded] would read `ref`.
      if (!mounted) {
        editor.dispose();
        return;
      }
      // The subconto of the header and of the table parts take their kinds from
      // the chart of accounts, which must be known before the first build: a
      // response after it would rebuild the whole form. If it cannot be loaded,
      // the page shows the error with «Повторити».
      if (_needsAccounts(editor.meta)) {
        try {
          await _accountsLoaded();
        } on Object {
          editor.dispose();
          rethrow;
        }
      }
      if (!mounted) {
        editor.dispose();
        return;
      }
      editor
        ..onChoiceNotices = _showChoiceNotices
        ..onSaved = _onSaved
        // A rejection by the form's own rules becomes the last error of the
        // screen context, like a rejection by the server.
        ..onLocalRefusal = ref
            .read(clientDiagnosticsProvider)
            .recordLocalRefusal
        ..addListener(_onEditorChanged);
      final stored = ref
          .read(layoutPrefsProvider.notifier)
          .get(UiPrefKeys.docFormPanelTab(editor.meta.code));
      setState(() {
        _editor = editor;
        _tableIndex = _firstTableWithRows(editor);
        _panelTab = stored is String ? stored : null;
      });
      _onEditorChanged();
      // Records a saved document that the user opened in the «Нещодавні» of the
      // section.
      if (editor.doc?.id case final id? when id.isNotEmpty) {
        ref.read(recentVisitsProvider.notifier).opened(id, editor.meta.code);
      }
      // A draft entered «на підставі» may come with fields the server filled
      // (the only contract of the counterparty).
      final notices = editor.doc?.choiceNotices ?? const <ServerNotice>[];
      if (notices.isNotEmpty) {
        WidgetsBinding.instance.addPostFrameCallback(
          (_) => _showChoiceNotices(notices),
        );
      }
    } on Object catch (e) {
      // The form of an initial body did not open: whoever put it is told why,
      // and «Повторити» opens an ordinary empty form. If the server failed to
      // answer, the body is kept, and «Повторити» opens the form with it again.
      if (_prepared case final prepared?
          when !prepared.saved && !keepsPreparedBody(e)) {
        prepared.report(PreparedFormRefused(describeError(e)));
        prepared.close();
        _prepared = null;
      }
      if (mounted) setState(() => _initError = e);
    }
  }

  /// Returns the editor of a new document that starts from the initial body of
  /// [prepared]. The body opens as a new draft (never as a saved document: no
  /// id, no version, not posted), and `doc.recalculate` follows immediately, so
  /// the fields, sums, states and warnings are the server's. A body that the
  /// server does not take as it is (1001) stays in the form with the server's
  /// messages at its fields and over the form, as after a failed save. A
  /// rejection of the type (no right, no such type) is the error of the page.
  Future<DocumentEditor> _openPrepared(
    LedgerApi api,
    DocumentTypeMeta meta,
    PreparedFormSession prepared,
  ) async {
    final body = prepared.body;
    final bodyType = body['type'];
    if (bodyType is String && bodyType.isNotEmpty && bodyType != meta.code) {
      final types = await ref.read(documentTypesProvider.future);
      final label =
          types.where((t) => t.code == bodyType).firstOrNull?.label ?? bodyType;
      throw UserError(
        'Підготовлений вміст — документ іншого виду («$label»), а форма — '
        '«${meta.label}»: його не прийнято',
      );
    }
    String? text(String key) => switch (body[key]) {
      final String s when s.isNotEmpty => s,
      _ => null,
    };
    final org =
        text('org') ?? (await ref.read(activeOrganizationFutureProvider))?.id;
    // If the form is gone meanwhile, nothing more is read: returns an empty
    // editor, which [_init] disposes.
    if (!mounted) return DocumentEditor(api: api, meta: meta);
    if (org == null) {
      throw const UserError('Спершу оберіть або створіть організацію');
    }
    // The body goes over the blank draft from the server (`doc.new`), as typed
    // values go over a new form: whatever the body does not name (the default
    // warehouse, the date of a new draft) comes from the blank draft.
    final blank = await api.docNew(
      meta.code,
      org,
      date: text('date') ?? (await _draftDate(org)).date,
    );
    final parts = preparedDocumentParts(meta, body);
    final header = {
      for (final e in blank.header.entries)
        // A value that the body sets drops the name that the blank draft had
        // for its own value.
        if (!parts.header.containsKey(e.key.split(r'$').first)) e.key: e.value,
      ...parts.header,
    };
    final subconto = parts.refs.any((r) => r.field.subcontoOf != null);
    // If the form is gone meanwhile, nothing more is read: [_init] disposes
    // what is built here.
    final accounts = mounted && subconto
        ? await ref.read(accountsProvider.future)
        : const <String, AccountMeta>{};
    final kinds = mounted && subconto
        ? await ref.read(subcontoKindsProvider.future)
        : const <String, SubcontoKind>{};
    // A form that is gone also does not ask the server to name and recalculate
    // the body.
    if (!mounted) return DocumentEditor(api: api, meta: meta);
    // Asks the server about the references of the body first (all at once). One
    // the user may not see is emptied, with a line that names neither its kind
    // nor its number. Sent to the recalculation, it would make the server
    // reject the whole form and name the kind of the document.
    final names = <(String, String), String?>{};
    final (doc, unseen) = await dropUnseenRefs(
      api,
      Document.fromJson({
        'type': meta.code,
        'org': org,
        'date': text('date') ?? blank.date,
        'number': text('number') ?? blank.number,
        'basedOn': ?text('basedOn'),
        'comment': text('comment') ?? blank.comment,
        'header': header,
        'tables': {...blank.tables, ...parts.tables},
      }),
      parts.refs,
      accounts: accounts,
      kinds: kinds,
      cache: names,
    );
    // The values of the body count as typed by the user: the server fills and
    // clears what depends on them (the only contract of the counterparty) and
    // reports it, as for a typed value.
    final editor = DocumentEditor(api: api, meta: meta)
      ..open(doc)
      ..markChanged(parts.changed);
    await editor.recalc();
    final error = editor.actionError;
    if (error is RpcException && !error.isValidation) {
      editor.dispose();
      throw error;
    }
    // The names next to the references come only from the server: the
    // recalculation response has them, but a rejection (1001) does not, so the
    // names requested above are used (no text of the body ever reaches the
    // screen).
    final (Document, List<String>)? named;
    try {
      named = await namePreparedRefs(
        api,
        editor.doc!,
        parts.refs,
        accounts: accounts,
        kinds: kinds,
        cache: names,
      );
    } on Object {
      editor.dispose();
      rethrow;
    }
    final refsNotAccepted = named?.$2 ?? const <String>[];
    if (named != null) editor.showNamed(named.$1);
    _notAccepted = [...parts.notAccepted, ...unseen, ...refsNotAccepted];
    prepared.report(
      PreparedFormOpened(
        body: editor.doc!.toJson(),
        notAccepted: [
          ..._notAccepted,
          for (final m in editor.validationErrors.all) m.message,
        ],
      ),
    );
    return editor;
  }

  /// Reports a save or a post of the form: whoever put the initial body learns
  /// what the server saved.
  void _onSaved(Document saved) => _prepared?.report(
    PreparedFormSaved(
      body: saved.toJson(),
      id: saved.id,
      posted: saved.isPosted,
    ),
  );

  /// Date of a new draft from the working period ([newDraftDate]).
  Future<DraftDate> _draftDate(String org) => newDraftDate(ref, org);

  GridLayoutChoice _layoutChoice(String table) =>
      _layoutChoices.putIfAbsent(table, () {
        final choice = GridLayoutChoice(
          prefsId: TableSectionGrid.layoutPrefsIdOf(table),
          store: ref.read(keyValueStoreProvider),
        );
        choice.addListener(_onLayoutChosen);
        return choice;
      });

  void _onLayoutChosen() {
    if (mounted) setState(() {});
  }

  /// Whether the table part [table] shows its rows as cards in the single
  /// scroll of a phone form, where its box takes the height of the cards.
  bool _cardsFlow(BuildContext context, TableMeta table) =>
      FormBody.flowsIn(context) &&
      !table.shape.isMatrix &&
      _layoutChoice(table.name).resolve(MediaQuery.sizeOf(context).width) ==
          GridLayout.cards;

  GlobalKey<TableSectionGridState> _gridKey(String table) =>
      _gridKeys.putIfAbsent(
        table,
        () => GlobalKey<TableSectionGridState>(debugLabel: table),
      );

  /// Where the keyboard is in the form now: a header field, «Коментар» or a
  /// cell of a table part; `null` if it is elsewhere (a button, the postings
  /// panel).
  FormFocusPlace? _focusPlace() {
    if (_commentFocus.hasFocus) {
      return FormFocusPlace.field(
        _editor?.meta.fieldByRole(FieldRole.comment)?.name ?? 'comment',
      );
    }
    if (_headerKey.currentState?.focusedField case final name?) {
      return FormFocusPlace.field(name);
    }
    for (final MapEntry(key: table, value: key) in _gridKeys.entries) {
      if (key.currentState?.focusedCell case (final row, final field)) {
        return FormFocusPlace.cell(table, row, field);
      }
    }
    // Covers the matrix of the timesheet or of the roster of shifts; otherwise
    // the keyboard would be lost after the first Ctrl+S.
    for (final MapEntry(key: table, value: (_, key)) in _matrixKeys.entries) {
      if (key.currentState?.focusedKeys case (final row, final col)) {
        return FormFocusPlace.matrix(table, row, col);
      }
    }
    return null;
  }

  /// Puts the keyboard at [place] (from [_focusPlace] of the same document's
  /// form before its first save).
  void _restoreFocus(FormFocusPlace place) {
    final e = _editor;
    if (e == null) return;
    final table = place.table;
    if (table == null) {
      final comment = e.meta.fieldByRole(FieldRole.comment)?.name ?? 'comment';
      if (place.field == comment) {
        _commentFocus.requestFocus();
      } else if (place.field case final name?) {
        _headerKey.currentState?.focusField(name);
      }
      return;
    }
    final index = e.tables.indexWhere((t) => t.name == table);
    if (index < 0) return;
    if (index != _tableIndex) setState(() => _tableIndex = index);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if ((place.rowKey, place.field) case (final row?, final col?)) {
        _matrixKey(table).currentState?.focusAt(row, col);
      } else {
        _gridKey(table).currentState?.focusCell(place.row, place.field);
      }
    });
  }

  /// `setState` for the parts of the form ([DocumentActions] …): an
  /// extension may not call the protected member itself.
  void _update(VoidCallback change) => setState(change);

  /// Opens «Пояснення розрахунку» of the number [subject] (`field:avgDaily`,
  /// `field:taxes/0/pdfo`) of the saved version the form shows. The header and
  /// the grids offer it only where the server marks the value as explained, and
  /// only while the form is that version unchanged. The card comes with a
  /// module of another edition ([explanationOpener]); without it the form
  /// offers no explanation.
  void _explain(String subject) {
    final opener = _opener;
    final doc = _editor?.doc;
    final id = doc?.id;
    if (opener == null || doc == null || id == null) return;
    if (_editor?.dirty ?? true) return;
    opener.open(context, (
      doc: id,
      subject: subject,
      version: doc.version,
    )).ignore();
  }

  /// The explanation opener of the build ([explanationOpener]); `null` if the
  /// build shows no explanations.
  ExplanationOpener? get _opener =>
      explanationOpenerOf(ref.read(activeModulesProvider));

  /// Handles Shift+F1 that no field or cell took: if the form was changed after
  /// the save that had the explanations, says that they come back with the next
  /// save.
  void _explainNotHere() {
    final (e, opener) = (_editor, _opener);
    if (opener == null) return;
    if (e == null || !e.dirty || !e.explainedOnSave) return;
    showInfoSnack(
      context,
      withHostKey(context, opener.afterSave, AppCommands.save),
    );
  }

  // --- build -------------------------------------------------------------------------

  /// The form replaces the placeholder of a document immediately
  /// ([DsDataSwitcher]), and the keys typed while it opened go to its field.
  /// The placeholder stays one state until the page has also entered
  /// ([PageEntrance]): a document that answers midway is not a new state, or a
  /// second placeholder would give the typed keys away before the form is
  /// there.
  @override
  Widget build(BuildContext context) => DsDataSwitcher(
    state: _initError != null
        ? 'error'
        : _editor == null || !pageEntered
        ? 'loading'
        : 'form',
    child: switch (_opener) {
      // The «?» of the form are named by the module that opens them.
      final opener? => ExplainLabel(label: opener.label, child: _page(context)),
      null => _page(context),
    },
  );

  Widget _page(BuildContext context) {
    // Changes of this document made elsewhere (another window, reposting
    // during a month closing, the VAT registry posting a draft).
    followChangesOnScreen(
      ref,
      (c) =>
          c.kind == AuditEntity.period ||
          c.kind == AuditEntity.system ||
          c.isDocument,
      (change) {
        final e = _editor;
        if (e == null) return;
        // A period closed or opened: the server's state of the document (its
        // fields, its commands) changes without a new version.
        if (change.kind == AuditEntity.period ||
            change.kind == AuditEntity.system) {
          unawaited(e.refreshStates());
        }
        // After a role change the server decides again what the user may do
        // with the document; a document the user may no longer access says so
        // and keeps what was typed.
        if (change.isAccess) unawaited(e.recheckAccess());
        if (change.isDocument && change.id == e.doc?.id) {
          // If a colleague changed the document this form shows and the form
          // has no edits, the form reloads and a snack bar says who did what.
          final announce = !e.dirty && isOthersChange(ref, change);
          final host = SnackHost.of(context);
          unawaited(
            e.serverChanged(by: change.by).then((_) {
              final doc = e.doc;
              if (!announce || !mounted || doc == null || e.dirty) return;
              final label =
                  '${e.meta.label} ${doc.number ?? ''} від ${Fmt.date(doc.date)}';
              host?.show('${othersChangeText(change, label)}. Форму оновлено');
            }),
          );
        }
      },
    );
    final splitId = docFormSplitIdOf(_editor?.doc, _editor?.meta);
    if (splitId != _splitId) {
      // After loading or posting, the other divider keeps its own state.
      _splitId = splitId;
      _panelCollapsed =
          SplitPrefs.read(ref, splitId)?.collapsed ??
          splitId == docFormNoRecordsSplitId;
    }
    // The shell restores `split.docForm.*` from the database after startup (a
    // page reload), and the header and Ctrl+Shift+D follow it.
    ref.listen(
      layoutPrefsProvider.select((m) => m[UiPrefKeys.split(splitId)]),
      (_, next) {
        final collapsed = SplitPrefs.fromJson(next)?.collapsed;
        if (collapsed != null && collapsed != _panelCollapsed) {
          setState(() => _panelCollapsed = collapsed);
        }
      },
    );
    final editor = _editor;
    if (_initError case final error?) {
      final basedOn = widget.basedOn;
      // The server refused to enter the document «на підставі» (1006):
      // retrying cannot help, the way out is back to the source.
      final refused =
          basedOn != null &&
          error is RpcException &&
          error.code == RpcErrorCode.businessRule;
      // Esc closes, as it closes the form. The page has no field to hold the
      // focus, so the frame takes it.
      return CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.escape): () =>
              unawaited(_close()),
        },
        child: Focus(
          autofocus: true,
          child: PageFrame(
            title: 'Документ',
            onBack: _close,
            child: refused
                ? Center(
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        ConstrainedBox(
                          constraints: const BoxConstraints(maxWidth: 640),
                          child: ErrorPanel(error: error),
                        ),
                        const SizedBox(height: 16),
                        FilledButton.icon(
                          key: const Key('back-to-source'),
                          onPressed: () => context.canPop()
                              ? context.pop()
                              : context.go(AppRoutes.document(basedOn)),
                          icon: const Icon(DsIcons.arrowLeft),
                          label: const Text(
                            'Повернутися до документа-підстави',
                          ),
                        ),
                      ],
                    ),
                  )
                : ErrorPanel(error: error, onRetry: _init),
          ),
        ),
      );
    }
    // The form is built once the page has entered: a first build in the middle
    // of the transition would stop the page midway. Until then the page is
    // empty, with a spinner only past the loading threshold.
    if (editor == null || !pageEntered) {
      return PageFrame(
        title: editor?.meta.label ?? 'Документ',
        child: const LoadingIndicator(label: 'Відкриття документа…'),
      );
    }
    if (!_shown) {
      _shown = true;
      // Once the form is there, the keyboard returns to where it was before the
      // first save gave the document its address.
      if (widget.focus case final place?) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) _restoreFocus(place);
        });
      }
      if (widget.showPostings) _revealPostings();
    }
    return ListenableBuilder(
      listenable: editor,
      builder: (context, _) {
        // If a role change means the user may no longer view the saved
        // document, which is unchanged here, shows «Немає доступу», as when
        // opening it by a link (there is nothing typed to lose).
        if (editor.accessLost case final lost?
            when !editor.dirty && !(editor.doc?.isNew ?? true)) {
          return CallbackShortcuts(
            bindings: {
              const SingleActivator(LogicalKeyboardKey.escape): () =>
                  unawaited(_close()),
            },
            child: Focus(
              autofocus: true,
              child: PageFrame(
                title: editor.meta.label,
                onBack: _close,
                child: ErrorPanel(error: lost, onRetry: _init),
              ),
            ),
          );
        }
        return _buildEditor(context, editor);
      },
    );
  }

  Widget _buildEditor(BuildContext context, DocumentEditor e) {
    final doc = e.doc!;
    final meta = e.meta;
    final form = DocumentFormContext(
      context: context,
      ref: ref,
      editor: e,
      // A service document, or one the server locks as a whole (a closed
      // period: `fieldStates[""]`).
      readOnly:
          meta.system ||
          doc.fieldStates.stateOf('').isReadOnly ||
          e.accessLost != null,
      ensureSaved: _ensureSaved,
      preparedKey: _prepared?.key,
    );
    final modules = ref.watch(activeModulesProvider);
    final extension = documentExtensionsOf(modules, meta.code);
    final own = _actions(form, extension);
    // What the modules put beside the rejection and beside «Провести» («Дії
    // біля місця») are actions of the host too, with their keys, busy state and
    // «⋮» on a phone.
    final places = _placeActions(e, modules, own);
    final actions = [
      ...own,
      for (final b in [...places.refusal, ...places.post]) b.action,
    ];
    // The toolbar may truncate the kind of the document, but never its number
    // and date: they take a separate line («Надходження товарів і послуг НТ-0…»
    // at 1440 with five buttons).
    final title = meta.label;
    final subtitle = _numberAndDate(doc);
    final panelDoc = PanelDoc.of(
      doc,
      meta,
      dirty: e.dirty,
      revision: e.revision,
    );
    // «Провести» of the panel is the one that keeps the form open.
    final post = actions.where((a) => a.id == _Ids.postStay).firstOrNull;
    // The tables of the postings take the size of the table parts.
    final panels = _inTableSize(
      FocusScope(
        node: _panelScope,
        child: DocumentPanels(
          doc: panelDoc,
          tab: _panelTab,
          focusNode: _panelFocus,
          onEscape: _focusDocument,
          onRestored: e.open,
          onSave: () async => await _ensureSaved() ? _editor?.doc?.id : null,
          // «Створити на підставі…» of the empty «Пов'язані документи»: the
          // kinds of «⋮» and «На підставі ▾», built in the panel's `Consumer`
          basedOnEntries: (ref) => _basedOnMenuEntries(ref, form.withRef(ref)),
          // «Провести» of the panel shows the postings: the form stays open.
          onPost: post != null && post.enabled
              ? () => _run(_Ids.postStay)
              : null,
          postKey: post?.shortcut ?? AppCommands.submitAndStay,
        ),
      ),
    );
    final postingsHeader = PostingsHeader(
      doc: panelDoc,
      tab: _panelTab,
      onTab: _selectPanelTab,
      collapsed: _panelIsCollapsed,
      onToggleCollapsed: () => _setPanelCollapsed(!_panelIsCollapsed),
    );
    // On a phone the strips, the header, the table parts, the totals and the
    // postings are in one scroll (FormBody.flowsIn); elsewhere the strips are
    // above the body and the postings are under the divider.
    final flow = FormBody.flowsIn(context);
    // The strips come and go smoothly, the form under them moves.
    final notes = DsBannerStack(
      children: _notes(form, extension, refusal: places.refusal),
    );
    var body = _body(
      e,
      readOnly: form.readOnly,
      notes: flow ? [notes] : const [],
      postings: flow
          ? KeyedSubtree(
              key: _flowPostingsKey,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  postingsHeader,
                  if (!_panelCollapsed) Expanded(child: panels),
                ],
              ),
            )
          : null,
      postingsExtent: _panelCollapsed
          ? null
          : DsSize.tab +
                (doc.isPosted
                    ? DsForm.tableMinHeight
                    : DsForm.tableInSightFor(0)),
    );
    body = extension.wrap(form, body);
    // The kinds of objects the reference fields name that the user cannot
    // open or create (`refAccess`): «Відкрити» and «Створити»
    // of such a field are disabled with the reason.
    body = RefAccessScope(access: doc.refAccess, child: body);
    return HelpTopicScope(
      topic: DocumentHelpTopic(meta.code, module: meta.module),
      // Ctrl+S, Ctrl+Enter, Ctrl+P, Alt+F: the actions; the keys of the
      // form itself below.
      child: ActionHost(
        key: _hostKey,
        actions: actions,
        // A command key pressed before the response to the last edit waits for
        // it: the server decides what can be done with the document.
        pending: () => _editor?.recalculation,
        child: CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.escape): () =>
                unawaited(_close()),
            // Postings panel; Alt+Shift+D when a browser
            // keeps Ctrl+Shift+D for itself.
            _postingsKey: _togglePostings,
            const SingleActivator(
              LogicalKeyboardKey.keyD,
              alt: true,
              shift: true,
            ): _togglePostings,
            const SingleActivator(LogicalKeyboardKey.f5): () =>
                unawaited(_reloadDocument()),
            if (_opener != null) AppCommands.explain: _explainNotHere,
            // The error places of the last save, one by one.
            FormErrorNote.nextKey: () => _stepError(forward: true),
            FormErrorNote.previousKey: () => _stepError(forward: false),
            // A type without print forms has no «Друк»: Ctrl+P says why.
            if (!actions.any((a) => a.id == _Ids.print))
              AppCommands.print: () => showInfoSnack(
                context,
                'Для документів виду «${meta.label}» немає друкованих форм',
              ),
          },
          // A separate focus scope ([_keepFocus]): a click outside a text field
          // moves the focus to the nearest enclosing scope, which is still
          // under the shortcut handlers.
          child: FocusScope(
            node: _scope,
            // No autofocus while the user types in a module's panel: a form
            // that the module opened takes the keyboard when the user comes
            // back to it (`PageKeyboard`).
            autofocus: PageKeyboard.isWithPages(context),
            child: Focus(
              canRequestFocus: false,
              skipTraversal: true,
              onKeyEvent: _onUndoKey,
              child: PageFrame(
                title: title,
                // « *» of unsaved changes: drawn, not copied.
                dirty: e.dirty,
                subtitle: subtitle,
                // A new document has no number to copy yet.
                subtitleCopyLabel: _copyNumberLabel,
                copySubtitle: !doc.isNew,
                fieldsFirst: true,
                onBack: _close,
                status: _status(form),
                actions: _toolbar(form, actions, extension, post: places.post),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (!flow) notes,
                    BusyBar(busy: e.busy || e.recalculating),
                    Expanded(
                      child: flow
                          ? body
                          : SplitPane(
                              key: _splitKey,
                              id: docFormSplitIdOf(doc, meta),
                              initialSecond: switch (docFormSplitIdOf(
                                doc,
                                meta,
                              )) {
                                docFormUnpostedSplitId =>
                                  CompactWindow.lowOf(context) ? 0.54 : 0.45,
                                docFormSplitId =>
                                  CompactWindow.lowOf(context) ? 0.24 : 0.30,
                                _ => 0.14,
                              },
                              minFirst: _formInSight(
                                e,
                                readOnly: form.readOnly,
                              ),
                              minSecond: doc.isPosted || !meta.postable
                                  ? 96
                                  : 64,
                              initialCollapsed:
                                  docFormSplitIdOf(doc, meta) ==
                                  docFormNoRecordsSplitId,
                              onCollapsedChanged: _onPanelCollapsed,
                              first: body,
                              secondHeader: postingsHeader,
                              second: DsSheetGround(
                                child: Material(
                                  color: DsSheetGround.themeOf(context)
                                      .colorScheme
                                      .surface,
                                  child: panels,
                                ),
                              ),
                            ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The date of a new draft of an opening document, which is «Введення залишків
/// необоротних активів» (`ASSET_OPENING`) or the core's «Введення залишків»
/// (`opening_balance`: for the balances that the wizard has no tab for). It is
/// the date of the opening balances of [org], the day before its accounting
/// starts, whatever the working period. Otherwise a document entered right
/// after the wizard would take 31.10.2026 of the working period October instead
/// of 30.09.2026, and the assets would go into the turnover of October. Returns
/// `null` if the document is not one of these, or the organization has no
/// accounting start date.
String? openingDraftDate(DocumentTypeMeta meta, CatalogItem org) {
  if (!meta.hasCapability('ASSET_OPENING') && meta.code != 'opening_balance') {
    return null;
  }
  final start = DateTime.tryParse(
    org.data['accountingStartDate']?.toString() ?? '',
  );
  return start == null ? null : defaultOpeningDate(start);
}

/// Returns the date of a new draft from the working period (see
/// [draftDateFor]). If the server date or the lock cannot be read, the draft
/// still opens: the server dates it and checks the lock when it is posted. The
/// form and the document journal (when it copies, F9) date their drafts with
/// this function.
Future<DraftDate> newDraftDate(WidgetRef ref, String org) async {
  final period = ref.read(workingPeriodProvider);
  String today;
  try {
    today =
        (await ref.read(systemInfoProvider.future)).today ??
        Fmt.iso(DateTime.now());
  } on Object {
    today = Fmt.iso(DateTime.now());
  }
  String? lock;
  // If the page is gone meanwhile, nothing more is read; the caller checks this
  // too.
  if (ref.context.mounted) {
    try {
      lock = await ref.read(lockDateProvider(org).future);
    } on Object {
      lock = null;
    }
  }
  return draftDateFor(period, today, lock);
}
