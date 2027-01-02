import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/diagnostics/client_diagnostics.dart';
import '../../../core/diagnostics/page_context_state.dart';
import '../../../core/json.dart';
import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/models/quick_fields.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/prepared_forms.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/screen_edits.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/form_builder/form_focus_place.dart';
import '../../../core/ui/form_error_note/form_error_note.dart';
import '../../../core/ui/form_grid/form_grid.dart';
import '../../../core/ui/pickers/pickers.dart';
import '../../../core/ui/page_frame/compact_window.dart';
import '../../../core/ui/page_transition/page_transition.dart';
import '../../../core/ui/split_pane/split_pane.dart';
import '../../../core/ui/unload_guard.dart';
import '../../../core/validation/error_stops.dart';
import '../../../core/validation/form_validation.dart';
import '../../../core/validation/validation_errors.dart';
import '../../../shell/place_actions/place_actions.dart';
import '../../../shell/routes.dart';
import '../../attachments/attachments_panel/attachments_panel.dart';
import '../../history/history_api.dart';
import '../../print/print_actions.dart';
import '../../print/print_button.dart';
import '../../users/others_changes.dart';
import '../../users/presence.dart';
import '../catalog_extensions.dart';
import '../catalog_slots.dart';
import '../catalog_item_dialog/catalog_item_dialog.dart';
import 'catalog_item_actions.dart';
import 'catalog_item_data.dart';
import 'catalog_item_leave.dart';
import 'catalog_item_page.dart';
import 'catalog_tables.dart';
import 'object_entries_panel.dart';
import '../../documents/table_section_grid.dart';

part 'catalog_item_view.dart';

/// A catalog item card with its fields, table parts and actions, used both by
/// the card page (`CatalogItemPage`) and by the card opened from a field
/// (`showCatalogItemDialog`).
///
/// The fields are a [FormBuilder] of «Код», «Назва» and the type's fields (for
/// a group, «Код» and «Назва»), with the server's state of the item
/// (`fieldStates`); a new item opened from a field is the quick card
/// (`FormBuilder.quick`). The actions come from the model
/// ([catalogItemActions]); what a type adds comes from [catalogExtensionsOf].
class CatalogItemForm extends ConsumerStatefulWidget {
  const CatalogItemForm({
    super.key,
    required this.meta,
    this.id,
    this.parent,
    this.group = false,
    this.copyOf,
    this.prefill = const {},
    this.leaveKey,
    this.org,
    this.choice,
    this.initialName,
    this.subtype,
    this.onClose,
    this.focus,
    this.draft,
    this.prepared,
  });

  final CatalogTypeMeta meta;

  /// The one-time key of a new item's initial body ([PreparedForms]): the card
  /// starts from that body applied over the empty item of `catalog.new`. A key
  /// that is gone (after a page reload) opens an ordinary empty card.
  final String? draft;

  /// The page of an item saved from a card opened with an initial body
  /// ([SavedCatalogItemRoute.prepared]).
  final PreparedFormSession? prepared;
  final String? id;
  final String? parent;
  final bool group;

  /// A new item copies the item with this id (F9 in the list).
  final String? copyOf;

  /// The `pageKey` of the route that shows the card: its `onExit` asks the card
  /// before the side menu, Ctrl+K or a link takes it away ([LeaveGuards]).
  final LocalKey? leaveKey;

  /// Field values of a new item (field name → value; a reference by id).
  final Map<String, String> prefill;

  /// Organization of the form the card was opened from (a card over a document
  /// of another organization). It is used instead of the active one as the
  /// default organization of a new item and of the choice conditions.
  final String? org;

  /// Context of the reference field the item is created for: the new item
  /// starts from `catalog.new {choice}` (its strict conditions filled in).
  final ChoiceRequest? choice;

  /// Name of a new item: the text typed in the field or the picker.
  final String? initialName;

  /// The subtype of a new item in a subtyped catalog (an object of «Проєкт»).
  final String? subtype;

  /// Embedded mode (a card opened from a field): the card does not touch the
  /// routes (no «←», no address change after creating, no route [LeaveGuards]).
  /// Closing (Esc after the unsaved-changes question, Ctrl+Enter after saving)
  /// calls this with the last item saved in the card, or `null` if nothing was
  /// saved.
  final ValueChanged<CatalogItem?>? onClose;

  bool get embedded => onClose != null;

  /// Where the keyboard goes once the card is shown: where it was before the
  /// first save gave the item its own address (as in a document form).
  final FormFocusPlace? focus;

  @override
  ConsumerState<CatalogItemForm> createState() => _CatalogItemFormState();
}

class _CatalogItemFormState extends ConsumerState<CatalogItemForm>
    with
        PrintingState<CatalogItemForm>,
        CatalogItemLeave,
        PageEntrance<CatalogItemForm>,
        PageContextState<CatalogItemForm> {
  /// The header height of the table part's grid as last laid out; `null` means
  /// one line ([DsGridSize.header]).
  double? _gridHeader;

  CatalogItem? _item;

  @override
  CatalogItem? get item => _item;

  @override
  CatalogItem? get lastSaved => _saved;

  @override
  Future<bool> saveBeforeLeave() => _save(reopenCreated: false);

  String? _parentRepr;
  Object? _loadError;
  Object? _saveError;
  ValidationErrors _errors = ValidationErrors.none;

  /// The method [_saveError] came from (`catalog.save`; for an error the card
  /// found by the type's rules, the call it did not send); `null` if not known:
  /// an error of a module's own part of the card.
  String? _saveMethod;

  /// The error of an extension's command (calculating a contract's schedule)
  /// that the banner currently shows.
  Object? _extensionError;

  /// The focus node of the save error banner ([FormErrorNote]): focus goes
  /// there for an error that has no field. It also marks the banner's place, so
  /// that a phone card can scroll to it.
  final _errorNoteFocus = FocusNode(debugLabel: 'catalog-errors');
  final _errorNoteKey = GlobalKey(debugLabel: 'catalog-errors');

  /// The flashes requested for the banner ([FormErrorNote.pulse]).
  int _errorNotePulse = 0;

  /// The position in the error list that the card last jumped to; «Наступна
  /// помилка» (F8) continues from it.
  int? _errorAt;

  /// Sequence of the user's field changes: a `choice.links.calculate` answer
  /// is applied only while no newer change was made.
  int _editSeq = 0;

  /// Names of the values in the card's «Аналітика» block chosen in the form (id
  /// → name), because the server names a block as a whole (`<field>$`).
  final _blockNames = <String, String>{};

  /// The server has no `choice.links.calculate` (older version): stop asking.
  bool _linksUnsupported = false;

  /// The last item saved in the card (embedded mode returns it).
  CatalogItem? _saved;

  /// Fields the server filled from the conditions of the field the item is
  /// created for: the quick card shows them.
  Set<String> _prefilled = const {};

  /// The card's own scope, below its keys (Ctrl+S, Ctrl+Enter, Esc).
  final _scope = FocusScopeNode(debugLabel: 'catalog-item');
  final _host = GlobalKey<ActionHostState>();
  final _form = GlobalKey<FormBuilderState>();

  /// The table parts of the item ([CatalogTypeMeta.tables]) below the
  /// fields, and their rows as the grid sees them.
  final _tablesKey = GlobalKey<CatalogTablesPanelState>();
  late final _tableSource = CatalogTableSource(
    meta: meta,
    item: () => _item!,
    update: (next, {changed}) {
      _editSeq++;
      _update(next);
      if (changed != null) unawaited(_applyLinksAt(changed));
    },
    errors: () => _errors.byKey(),
    choice: () => _choiceFor(''),
  );

  /// The «Таблиця / Картки» layout of each table part, kept on the device as in
  /// document forms: the part's grid shows it, and a phone's body
  /// ([FormBody.restGrows]) lays out the cards of the shown table part in its
  /// single scroll.
  final _layoutChoices = <String, GridLayoutChoice>{};

  GridLayoutChoice _layoutChoice(String table) =>
      _layoutChoices.putIfAbsent(table, () {
        final choice = GridLayoutChoice(
          prefsId: TableSectionGrid.layoutPrefsIdOf(table),
          store: ref.read(keyValueStoreProvider),
        );
        choice.addListener(_onLayoutChosen);
        return choice;
      });

  /// Another layout or another table part shown: the body follows.
  void _onLayoutChosen() {
    if (mounted) setState(() {});
  }

  /// The route of the card and the focus node of its navigator
  /// ([_keepFocus]).
  ModalRoute<Object?>? _route;
  FocusNode? _navigatorFocus;

  CatalogTypeMeta get meta => widget.meta;

  /// What the core and the modules add to the card of the type (the
  /// modules never change while the app runs, so it is read, not watched).
  CatalogExtensions get _extension =>
      catalogExtensionsOf(ref.read(activeModulesProvider), meta.code);

  /// Set if the card was opened with an initial body ([CatalogItemForm.draft]):
  /// it tells whoever supplied the body what happens to the card.
  PreparedFormSession? _prepared;

  /// The first save gave the item its address: the page there reports on,
  /// this one does not close the session.
  bool _handedOver = false;

  /// What of the initial body the card did not take ([applyPreparedBody]);
  /// shown in a strip over the fields until the user closes it.
  List<String> _notAccepted = const [];

  @override
  void initState() {
    super.initState();
    _prepared =
        widget.prepared ??
        switch (widget.draft) {
          final String key when widget.id == null && !widget.embedded =>
            ref
                .read(preparedFormsProvider)
                .claim(key, PreparedFormKind.catalogItem),
          _ => null,
        };
    FocusManager.instance.addListener(_keepFocus);
    unawaited(_load());
  }

  /// The open item as it is now, for a bug report and the modules' screen
  /// context.
  @override
  PageContext? get pageContext {
    final item = _item;
    if (item == null) return null;
    return PageContext(
      kind: 'catalogItem',
      title: '${item.kindLabel(meta.label)}: ${item.display}',
      // `toJson` is what `catalog.save` sends, so the deletion mark is added
      // here.
      data: {
        'type': meta.code,
        ...item.toJson(),
        'deletionMark': item.deletionMark,
        'unsavedChanges': dirty,
      },
      focusField: _focusScreenField,
    );
  }

  /// The keyboard into the field at [path] (`data.edrpou`, `name`,
  /// `data.bankAccounts[0].iban`) for a module
  /// (`ScreenContextReader.focusField`): the way «Наступна помилка»
  /// (F8) leads to a place of the card.
  ScreenFocusCode _focusScreenField(String path) {
    final item = _item;
    if (item == null || !mounted) return ScreenFocusCode.closed;
    final place = ValidationErrors.placeOf(
      path,
      form: ValidationForm.catalogItem,
    );
    final led = switch (ErrorStops.stopOf(place, FormOrder.ofCatalog(meta))) {
      FieldStop(:final field) => _form.currentState?.showError(field),
      CellStop(:final table, :final row, :final column)
          when (place.column == null || column != null) &&
              (row == null ||
                  row <
                      switch (item.data[table]) {
                        final List<Object?> rows => rows.length,
                        _ => 0,
                      }) =>
        _tablesKey.currentState?.focusError(table, row: row, column: column),
      _ => false,
    };
    return led == true ? ScreenFocusCode.focused : ScreenFocusCode.unknownPath;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
    _navigatorFocus = Navigator.maybeOf(context)?.focusNode;
  }

  @override
  void dispose() {
    if (!_handedOver) _prepared?.close();
    FocusManager.instance.removeListener(_keepFocus);
    _scope.dispose();
    _errorNoteFocus.dispose();
    for (final c in _layoutChoices.values) {
      c.dispose();
    }
    super.dispose();
  }

  /// Keeps focus in the card while it is the current page.
  ///
  /// An address typed in the browser or taken from its history (from the
  /// journal to `#/catalogs/counterparty/<id>`) builds the catalog's list below
  /// the card in one go. The list loads after the card, and its table's
  /// autofocus takes focus into that hidden page, so Ctrl+S and Ctrl+Enter
  /// would never reach the card. Focus that lands in another page of the same
  /// navigator (or on a page's own scope, above the keys) is brought back; the
  /// shell around the pages and dialogs keep theirs.
  void _keepFocus() {
    // A card opened from a field keeps its focus itself (its route traps it).
    if (widget.embedded) return;
    if (!mounted || leaving || _scope.hasFocus) return;
    final focus = FocusManager.instance.primaryFocus;
    final route = _route;
    final navigator = _navigatorFocus;
    if (focus == null || route == null || navigator == null) return;
    if (!route.isCurrent || !route.isActive) return;
    if (focus != navigator && !focus.ancestors.contains(navigator)) return;
    _scope.requestFocus();
  }

  Future<void> _load() async {
    _tablesKey.currentState?.cancelPendingEdits();
    setState(() => _loadError = null);
    try {
      final item = await loadCatalogItem(
        ref,
        meta,
        CatalogItemSource(
          id: widget.id,
          parent: widget.parent,
          group: widget.group,
          copyOf: widget.copyOf,
          prefill: widget.prefill,
          org: widget.org,
          choice: widget.choice,
          initialName: widget.initialName,
          fromField: widget.embedded,
          subtype: widget.subtype,
        ),
      );
      if (!mounted) return;
      final prepared = _prepared;
      final fromBody = prepared != null && !prepared.saved && item.isNew
          ? await applyPreparedBody(ref, meta, item, prepared.body)
          : null;
      if (!mounted) return;
      final shown = fromBody?.item ?? item;
      final parentRepr = await catalogParentRepr(ref, meta, shown.parent);
      if (!mounted) return;
      final typed = (widget.initialName ?? '').trim().isNotEmpty;
      setState(() {
        _item = shown;
        _parentRepr = parentRepr;
        // A new card that starts with a typed or passed name already holds the
        // user's text, so Esc and «Скасувати» ask before discarding it (for a
        // name the server composes, the text is in its fields). A card with an
        // initial body is unsaved content too.
        markDirty(
          fromBody != null ||
              (widget.embedded &&
                  item.isNew &&
                  (item.name.trim().isNotEmpty ||
                      (meta.nameComputed && typed))),
        );
        _prefilled = widget.embedded && item.isNew
            ? prefilledFields(meta, item)
            : const {};
      });
      if (fromBody != null) {
        // The card says over itself what it did not take from the body, instead
        // of dropping it silently.
        setState(() => _notAccepted = fromBody.notAccepted);
        prepared!.report(
          PreparedFormOpened(
            body: shown.toJson(),
            notAccepted: fromBody.notAccepted,
          ),
        );
      }
    } on Object catch (e) {
      // A failure of the server to answer keeps the body: «Повторити» opens
      // the card with it again (as the form of a document).
      if (_prepared case final prepared?
          when !prepared.saved && !keepsPreparedBody(e)) {
        prepared.report(PreparedFormRefused(describeError(e)));
        prepared.close();
        _prepared = null;
      }
      if (mounted) setState(() => _loadError = e);
    }
  }

  void _update(CatalogItem item) {
    setState(() {
      _item = item;
      markDirty(true);
    });
  }

  /// A value typed in the field [name] of the card.
  void _onField(
    String name,
    Object? value, {
    String? repr,
    bool commit = true,
  }) {
    final item = _item!;
    switch (name) {
      case 'code':
        _update(
          item.copyWith(
            code: value?.toString() ?? '',
            warnings: item.warningsWithout(name),
          ),
        );
      case 'name':
        _update(
          item.copyWith(
            name: value?.toString() ?? '',
            warnings: item.warningsWithout(name),
          ),
        );
      default:
        // For a field of a type in the card's «Аналітика» block, the value goes
        // into the block.
        if (AnalyticsBlocks.assign(item.data, meta.fields, name, value)
            case final edit?) {
          final data = deepCopyMap(item.data);
          data[edit.field] = edit.value;
          if (value is String && value.isNotEmpty) {
            if (repr != null) _blockNames[value] = repr;
            // Under the path too: the server gave the text of the old value.
            for (final at in {name, edit.path}) {
              data['$at\$'] = repr ?? _blockNames[value];
            }
          }
          _editSeq++;
          _update(
            item.copyWith(
              data: data,
              warnings: item.warningsWithout(edit.field),
            ),
          );
          return;
        }
        final f = meta.fields.firstWhere((f) => f.name == name);
        final data = deepCopyMap(item.data);
        final before = item.data[name];
        if (!dirty && jsonEncode(before) == jsonEncode(value)) {
          // The saved card already has this value, so there is no edit, at most
          // a new name for it (its item was renamed in its own card by
          // Ctrl+Shift+F4), which leaves the card saved (as in a document
          // form).
          if (repr != null && repr != item.data[f.reprKey]) {
            data[f.reprKey] = repr;
            setState(() => _item = item.copyWith(data: data));
          }
          return;
        }
        data[name] = value;
        // The value's name follows it, also for an account, whose name the
        // server gives under `<name>$` too (otherwise «93» would show «93
        // Адміністративні витрати», the name of 92), as a document header and a
        // simple form do.
        if (repr != null ||
            f.kind.hasRepresentation ||
            data.containsKey(f.reprKey)) {
          data[f.reprKey] = repr;
        }
        _editSeq++;
        // The server's warning about this field no longer applies.
        _update(
          item.copyWith(data: data, warnings: item.warningsWithout(name)),
        );
        if (commit) {
          // The value before the change: a field still filled from the object
          // chosen before follows the new one (`previous`).
          unawaited(_applyLinksAt(name, previous: {name: ?before}));
        }
    }
  }

  /// Organization of the item for choice conditions: its own `org` field in an
  /// `orgScoped` catalog (a contract, an employee), otherwise the active
  /// organization.
  String? _orgOf(CatalogItem item) {
    final active = widget.org ?? ref.read(activeOrgIdProvider);
    if (!meta.orgScoped) return active;
    final field = meta.fields
        .where(
          (f) => f.kind == FieldKind.ref && f.refType == organizationCatalog,
        )
        .firstOrNull;
    final own = item.data[field?.name ?? 'org']?.toString();
    return own == null || own.isEmpty ? active : own;
  }

  ChoiceRequest _choiceFor(String field) {
    final item = _item!;
    return (
      form: ChoiceForm.catalog(meta.code),
      field: field,
      table: null,
      org: _orgOf(item),
      date: null,
      values: item.data,
      row: null,
    );
  }

  /// Calls `choice.links.calculate` after the user changes the field at [path]
  /// (`kind`, or a cell of a table part: `materials[0].item`): the server
  /// clears the fields that no longer satisfy their strict conditions and fills
  /// those with `fillFrom` / `autoFill`; its notices go to a snack.
  ///
  /// The values carry the item's standard `code` and `name`: the type may fill
  /// the name from a reference (`nameFillFrom`: an employee's full name from
  /// the chosen individual), as a change with the path `name`, and make it
  /// read-only while the reference is filled (`fieldStates.name`). The response
  /// also brings the read-only fields that the save computes («Рахунок зносу»
  /// of a fixed asset, «МФО банку»); a stored item sends its `id`, so its own
  /// `fill` reads it.
  Future<void> _applyLinksAt(String path, {JsonMap previous = const {}}) async {
    final item = _item;
    if (item == null || item.isGroup || _linksUnsupported) return;
    final seq = _editSeq;
    final ChoiceLinks links;
    final choice = _choiceFor(path);
    try {
      links = await ref
          .read(apiProvider)
          .choiceLinks(
            (
              form: choice.form,
              field: choice.field,
              table: choice.table,
              org: choice.org,
              date: choice.date,
              values: {...item.data, 'code': item.code, 'name': item.name},
              row: choice.row,
            ),
            [path],
            previous: previous,
            id: item.id,
          );
    } on RpcException catch (e) {
      if (e.code == RpcErrorCode.methodNotFound) _linksUnsupported = true;
      return;
    } on Object {
      // Links are a convenience: saving checks the conditions again.
      return;
    }
    if (!mounted || seq != _editSeq || links.isEmpty) return;
    final current = _item!;
    final standard = {
      for (final c in links.changes)
        if (c.path == 'code' || c.path == 'name') c.path: c.value,
    };
    final data = applyChoiceChanges(current.data, [
      for (final c in links.changes)
        if (!standard.containsKey(c.path)) c,
    ]);
    if (links.changes.isNotEmpty || !links.fieldStates.isEmpty) {
      _update(
        current.copyWith(
          data: data,
          // Applies the states the links set for the new values (an employee's
          // name is read-only while an individual is chosen).
          fieldStates: current.fieldStates.withStates(links.fieldStates),
          code: standard.containsKey('code')
              ? standard['code']?.toString() ?? ''
              : null,
          name: standard.containsKey('name')
              ? standard['name']?.toString() ?? ''
              : null,
        ),
      );
    }
    if (links.notices.isNotEmpty) {
      showInfoSnack(context, links.notices.map((n) => n.message).join('\n'));
    }
  }

  CatalogFormContext _contextOf(CatalogItem item) => CatalogFormContext(
    context: context,
    ref: ref,
    meta: meta,
    item: item,
    org: _orgOf(item),
    dirty: dirty,
    onError: _onExtensionError,
    preparedKey: _prepared?.key,
  );

  /// A failed save or check: the banner, the messages under the fields and
  /// in the cells, the keyboard on the first place of the errors
  /// ([_stepError]).
  void _showErrors(Object error) {
    setState(() {
      _saveError = error;
      _saveMethod = 'catalog.save';
      _errors = ValidationErrors.of(error, form: ValidationForm.catalogItem);
    });
    _tablesKey.currentState?.revealErrors(_errors.byKey());
    _errorAt = null;
    _stepError(forward: true);
  }

  /// The error locations of the banner shown now ([ErrorStops]).
  ErrorStops get _errorStops =>
      ErrorStops.of(_errors, FormOrder.ofCatalog(meta));

  /// Goes to the first error after a failed save, and on «Наступна помилка»
  /// (F8, the banner's button) or «Попередня помилка» (Shift+F8) to the next or
  /// previous one: a card field, a table part cell (its tab opens; a phone
  /// expands the row's card) or the banner, the same way as in a document form.
  void _stepError({required bool forward}) {
    if (_saveError == null || _item == null) return;
    final stops = _errorStops;
    final at = stops.step(_errorAt, forward: forward);
    _errorAt = at;
    final stop = stops.stops[at];
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final led = switch (stop) {
        FieldStop(:final field) => _form.currentState?.showError(field),
        CellStop(:final table, :final row, :final column) =>
          _tablesKey.currentState?.focusError(table, row: row, column: column),
        BannerStop() => false,
      };
      if (led != true) _showErrorNote();
    });
    // F8 changes nothing else, so a frame has to be requested for the callback
    // to run.
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  /// The error banner takes the focus (a screen reader reads it) and flashes,
  /// and a phone card scrolls smoothly to it.
  void _showErrorNote() {
    setState(() => _errorNotePulse++);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _errorNoteFocus.requestFocus();
      final place = _errorNoteKey.currentContext;
      if (place != null) unawaited(revealSmoothly(place, alignment: 0));
    });
  }

  /// Where focus is in the card now: a form field, or `null` if elsewhere (a
  /// table part keeps its own focus; a button).
  FormFocusPlace? _focusPlace() => switch (_form.currentState?.focusedField) {
    final String name => FormFocusPlace.field(name),
    null => null,
  };

  /// Puts the keyboard back to [place] after a save ([_focusPlace] before
  /// it): the save commits the field being edited by taking its focus.
  void _restoreFocus(FormFocusPlace? place) {
    final name = place?.field;
    if (name == null || place?.table != null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _form.currentState?.focusField(name);
    });
  }

  Future<bool> _save({bool reopenCreated = true}) async {
    if (_item == null) return false;
    // Ctrl+S keeps the keyboard where it was
    final place = _focusPlace();
    // A cell being edited in a table part is first written into the item; an
    // invalid one stops the save and leaves the cell open.
    if (!(_tablesKey.currentState?.commitPendingEdits() ?? true)) return false;
    // Commits the text field being edited. The card's own scope is not
    // unfocused, because that would move focus above its keys; nor is a table
    // grid, which keeps its cursor; nor are the buttons, which commit nothing
    // and give focus back to their button when the save ends (otherwise,
    // «Записати» chosen from «Записати і закрити ▾» with the keyboard would
    // leave focus nowhere).
    final focused = FocusManager.instance.primaryFocus;
    if (focused != null &&
        focused is! FocusScopeNode &&
        focused.context?.findAncestorWidgetOfExactType<ActionButtons>() ==
            null &&
        !(_tablesKey.currentState?.contains(focused) ?? false)) {
      focused.unfocus();
    }
    final item = _item!;
    final messages = validateCatalogCard(meta, item);
    if (messages.isNotEmpty) {
      final refusal = clientValidationError(messages);
      // The last error of the screen context, as a refusal of the server.
      ref
          .read(clientDiagnosticsProvider)
          .recordLocalRefusal('catalog.save', refusal);
      _showErrors(refusal);
      return false;
    }
    setState(() {
      _saveError = null;
      _errors = ValidationErrors.none;
    });
    try {
      final saved = await ref.read(apiProvider).catalogSave(meta.code, item);
      if (!mounted) return true;
      setState(() {
        _item = saved;
        _saved = saved;
        markDirty(false);
      });
      _prepared?.report(PreparedFormSaved(body: saved.toJson(), id: saved.id));
      _extension.afterSave(_contextOf(saved));
      // A save warning (the check digit of a code) is part of the outcome and
      // must not be lost behind «Записано», so the snack shows it too: a card
      // that closes on Ctrl+Enter keeps nothing on screen.
      if (saved.warnings.isEmpty) {
        showInfoSnack(context, 'Записано: ${saved.display}');
      } else {
        showSnack(
          context,
          'Записано: ${saved.display}. '
          '${[for (final w in saved.warnings) w.line].join(' ')}',
          tone: StatusTone.warning,
        );
      }
      if (reopenCreated &&
          !widget.embedded &&
          widget.id == null &&
          saved.id != null) {
        // The card at its own address is a new page, so focus goes back to
        // where it was (as `SavedDocumentRoute` does for a document); a card
        // with an initial body keeps reporting there.
        _handedOver = _prepared != null;
        context.replace(
          AppRoutes.catalogItem(meta.code, saved.id!),
          extra: _prepared == null
              ? place
              : SavedCatalogItemRoute(focus: place, prepared: _prepared),
        );
      } else {
        _restoreFocus(place);
      }
      return true;
    } on Object catch (e) {
      if (!mounted) return false;
      _showErrors(e);
      if (ConflictInfo.fromRpc(e) case final info?) {
        unawaited(_conflict(info, item));
      }
      return false;
    }
  }

  Future<void> _conflict(ConflictInfo info, CatalogItem form) async {
    final reload = await resolveCatalogConflict(
      context,
      ref,
      meta: meta,
      info: info,
      form: form,
    );
    if (!reload || !mounted) return;
    setState(() {
      _saveError = null;
      markDirty(false);
    });
    await _load();
  }

  /// [CatalogFormContext.onError]: the banner and the field messages, as
  /// after a save; `null` clears them once the command succeeded.
  void _onExtensionError(
    Object? error, [
    ValidationErrors fields = ValidationErrors.none,
  ]) {
    if (!mounted) return;
    setState(() {
      if (error == null) {
        if (_extensionError != null && identical(_saveError, _extensionError)) {
          _saveError = null;
          _errors = ValidationErrors.none;
        }
        _extensionError = null;
        return;
      }
      _extensionError = error;
      _saveError = error;
      _saveMethod = null;
      _errors = fields;
    });
  }

  Future<String?> _history() async {
    final item = _item;
    if (item == null || item.id == null) return null;
    final restored = await showCatalogHistory(
      context,
      meta: meta,
      item: item,
      dirty: dirty,
    );
    if (!restored || !mounted) return null;
    await _load();
    return 'Версію відновлено';
  }

  Future<String?> _saveAndClose() async {
    if (await _save(reopenCreated: false) && mounted) await close();
    return null;
  }

  Future<String?> _toggleDeletion() async {
    final item = _item;
    final id = item?.id;
    if (item == null || id == null) return null;
    final updated = await ref
        .read(apiProvider)
        .catalogMarkDeleted(meta.code, id, !item.deletionMark);
    if (mounted) setState(() => _item = updated);
    return null;
  }

  /// Runs a card command that a module provides («Створити бак» on the vehicle
  /// card): calls its method with `{org, id}`, then reads the card again, since
  /// the command changed the item on the server. Unsaved changes must be saved
  /// first.
  Future<String?> _runCommand(CommandMeta command) async {
    final item = _item;
    final id = item?.id;
    if (item == null || id == null) return null;
    if (dirty) {
      return withHostKey(context, 'Спершу запишіть елемент', AppCommands.save);
    }
    await ref.read(rpcProvider).call(command.method, {
      'org': ?_orgOf(item),
      'id': id,
    });
    if (!mounted) return null;
    final updated = await ref.read(apiProvider).catalogGet(meta.code, id);
    if (mounted) setState(() => _item = updated);
    return null;
  }

  /// The saved item in a print form of its type ([form] `null`: the
  /// default one); unsaved changes are saved first.
  Future<String?> _printItem([PrintFormMeta? form]) async {
    final item = _item;
    if (item == null || item.isNew || item.id == null) return null;
    if (dirty) {
      return withHostKey(context, 'Спершу запишіть елемент', AppCommands.save);
    }
    await printTarget(CatalogPrint(meta.code, item.id!, form: form?.code));
    return null;
  }

  /// A colleague changed the item this card shows while it has no edits: a
  /// snack bar says who did what, and «Оновити» loads the new version.
  void _onChange(ChangeNotification change) {
    final item = _item;
    if (change.isAccess && item?.id != null) {
      unawaited(_recheckAccess(item!));
      return;
    }
    if (!change.isCatalog ||
        item == null ||
        item.id == null ||
        change.id != item.id ||
        dirty ||
        (_host.currentState?.busy ?? false) ||
        !isOthersChange(ref, change)) {
      return;
    }
    showSnack(
      context,
      othersChangeText(
        change,
        '${item.kindLabel(meta.label)}: ${item.display}',
      ),
      action: SnackAction('Оновити', () {
        if (mounted && !dirty) unawaited(_load());
      }),
    );
  }

  /// The users' roles changed («Зміна прав під час роботи»). An unchanged card
  /// reads the item again (its commands and field states, or «Немає доступу» if
  /// the item is no longer the user's to see). A card with changes keeps them
  /// and, if the server now rejects the item, says above the fields that a save
  /// will be rejected.
  Future<void> _recheckAccess(CatalogItem item) async {
    if (!dirty) return _load();
    try {
      await ref.read(apiProvider).catalogGet(meta.code, item.id!);
    } on RpcException catch (e) {
      if (!mounted || !e.isForbidden || !dirty) return;
      _saveMethod = 'catalog.get';
      setState(
        () => _saveError = RpcException(
          code: e.code,
          message:
              'Немає доступу. ${e.message}\nЗапис буде відхилено: набране '
              'лишається в картці, але не збережене.',
          data: e.data,
        ),
      );
    } on Object {
      return;
    }
  }

  // ---- build -------------------------------------------------------------

  @override
  Widget build(BuildContext context) {
    followChangesOnScreen(ref, (c) => c.isCatalog, _onChange);
    final item = _item;
    // Loads the type's print forms (`print.form.list {catalogType}`): the card
    // gets «Друк» (Ctrl+P) only if the server has any.
    final printForms = item == null || item.isNew
        ? const <PrintFormMeta>[]
        : (ref.watch(catalogPrintFormsProvider(meta.code)).value ??
              const <PrintFormMeta>[]);
    final extra = item == null
        ? const <AppAction>[]
        : _extension.actions(_contextOf(item));
    // What the modules put next to the error («Дії біля місця»): host actions,
    // with their buttons in the banner.
    final refusal = _refusalActions();
    final actions = catalogItemActions(
      meta: meta,
      item: item,
      fromField: widget.embedded,
      printable: printForms.isNotEmpty,
      save: () async {
        await _save();
        return null;
      },
      saveAndClose: _saveAndClose,
      toggleDeletion: _toggleDeletion,
      history: _history,
      print: _printItem,
      runCommand: _runCommand,
      extra: extra,
    );
    return ActionHost(
      key: _host,
      actions: [...actions, for (final b in refusal) b.action],
      child: widget.embedded
          ? _buildCard(item, printForms, refusal)
          : _buildPage(item, printForms, actions, refusal),
    );
  }

  /// The actions the modules put next to the error in the banner shown now,
  /// with a copy of it ([RefusalPlace]). They are read from the card state when
  /// built and again on press ([Place.actionsOf]); there are none without the
  /// banner.
  List<PlaceButton> _refusalActions() => Place.refusal.actionsOf(
    ref.watch(activeModulesProvider),
    () {
      final error = _saveError;
      final item = _item;
      if (error == null || item == null) return null;
      final rpc = error is RpcException ? error : null;
      return RefusalPlace(
        object: PlaceObjectKind.catalogItem,
        type: meta.code,
        id: item.id,
        method: _saveMethod,
        code: rpc?.code,
        kind: rpc?.kind,
        // The text of the banner.
        message: describeError(error),
        fields: [for (final m in _errors.all) RefusalField.of(m)],
        local: isClientValidation(error),
      );
    },
    context: context,
    ref: ref,
  );

  Future<void> _pickParent() async {
    final picked = await pickCatalogItem(
      context,
      type: meta.code,
      groupsOnly: true,
    );
    if (picked == null || picked.id == _item?.id || !mounted) return;
    _setParent(picked.id, picked.display);
  }

  /// «Усі реквізити» of the quick card is on ([FormBuilder.onAllFieldsChanged]).
  bool _allFields = false;

  void _onAllFields(bool all) => setState(() => _allFields = all);

  void _closeBanner() => setState(() => _saveError = null);

  void _closeNotAccepted() => setState(() => _notAccepted = const []);

  /// Sets the «Група» of a hierarchical catalog item; [id] `null` means the top
  /// level.
  void _setParent(String? id, String? repr) {
    setState(() => _parentRepr = repr);
    _update(_item!.copyWith(parent: () => id));
  }
}
