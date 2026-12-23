import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../format/formatters.dart';
import '../../models/models.dart';
import '../../providers.dart';
import '../actions/app_commands.dart';
import '../app_dialog/app_dialog.dart';
import '../async_view/async_view.dart';
import '../catalog_card.dart';
import '../catalog_columns.dart';
import '../dense_table/dense_table.dart';
import '../ds/ds.dart';
import '../error_view/error_view.dart';
import '../input_mode/input_mode.dart';
import '../typed_ahead.dart';

export '../app_dialog/app_dialog.dart';

/// Chosen value of a reference field.
typedef RefChoice = ({String id, String display});

/// Opens the right picker for [refType]: documents if it is a document type
/// code or `document` (any type), or if [refKind] is `document`; catalog items
/// otherwise.
///
/// [choice] is the context of the form field being filled: the server applies
/// the field's choice parameters to the list, and the dialog shows them as
/// chips.
///
/// [current] is the id the field holds now. Without [initialSearch] the picker
/// opens on it (its page, with the cursor on its row), so pressing Enter
/// without moving keeps the value, as in BAS. The caller compares the result
/// with [current] ([isSameChoice]) and changes nothing if it is the same.
Future<RefChoice?> pickReference(
  BuildContext context, {
  required String refType,
  RefKind? refKind,
  String? org,
  String initialSearch = '',
  ChoiceRequest? choice,
  Map<String, List<Object?>>? dataIn,
  String? current,
  String? openRefused,
  bool withGroups = false,
  String? subtype,
}) async {
  final typeAhead = PickerTypeAhead.start();
  try {
    return await _pickReference(
      context,
      refType: refType,
      refKind: refKind,
      org: org,
      initialSearch: initialSearch,
      choice: choice,
      dataIn: dataIn,
      subtype: subtype,
      current: current,
      openRefused: openRefused,
      withGroups: withGroups,
    );
  } finally {
    typeAhead.stop();
  }
}

Future<RefChoice?> _pickReference(
  BuildContext context, {
  required String refType,
  RefKind? refKind,
  String? org,
  required String initialSearch,
  ChoiceRequest? choice,
  Map<String, List<Object?>>? dataIn,
  String? current,
  String? openRefused,
  bool withGroups = false,
  String? subtype,
}) async {
  final container = ProviderScope.containerOf(context, listen: false);
  List<DocumentTypeMeta> docTypes;
  try {
    docTypes = await container.read(documentTypesProvider.future);
  } on Object {
    docTypes = const [];
  }
  if (!context.mounted) return null;
  final anyDocument = refType == FieldMeta.anyDocumentRef;
  final docType = docTypes.where((t) => t.code == refType).firstOrNull;
  if (anyDocument || docType != null || refKind == FieldMeta.documentRefKind) {
    final doc = await showPageBoundDialog<DocListItem>(
      context,
      builder: (_) => DocumentPickerDialog(
        type: docType,
        org: org,
        initialSearch: initialSearch,
        choice: choice,
        current: current,
      ),
    );
    return doc == null
        ? null
        : (
            id: doc.id,
            display: documentDisplay(doc.typeLabel, doc.number, doc.date),
          );
  }
  if (!context.mounted) return null;
  final item = await pickCatalogItem(
    context,
    type: refType,
    org: org,
    initialSearch: initialSearch,
    choice: choice,
    dataIn: dataIn,
    current: current,
    openRefused: openRefused,
    withGroups: withGroups,
    subtype: subtype,
  );
  final id = item?.id;
  if (id == null) return null;
  // Shown by the presentation of its catalog («UAH Гривня»).
  CatalogTypeMeta? catalog;
  try {
    catalog = await container.read(catalogTypeProvider(refType).future);
  } on Object {
    catalog = null;
  }
  return (id: id, display: item!.presentedBy(catalog?.presentation));
}

/// Whether the picker returned the value the field already holds (Enter on the
/// row it opened on). The field then changes nothing: the row is not
/// recalculated and no «changed» mark appears.
bool isSameChoice(Object? chosen, Object? current) =>
    chosen != null &&
    current != null &&
    chosen.toString() == current.toString();

/// `Реалізація РН-000012 від 15.03.2026`.
String documentDisplay(String typeLabel, String number, String date) =>
    '$typeLabel $number від ${Fmt.date(date)}'.trim();

/// Opens a selection dialog for catalog [type]. Returns the chosen item, or
/// `null` if cancelled. The dialog opens on the item [current] (its id) or, for
/// a field that keeps the item's code (`codeOf`), on the item with code
/// [currentCode] (see [pickReference]). [openRefused] says why the user may not
/// open [type] cards (`refAccess` of the field's form,
/// `RefAccess.openRefusal`): F2 shows it under the list instead of opening a
/// card the server would reject.
Future<CatalogItem?> pickCatalogItem(
  BuildContext context, {
  required String type,
  String? org,
  String initialSearch = '',
  bool groupsOnly = false,
  ChoiceRequest? choice,
  Map<String, List<Object?>>? dataIn,
  String? current,
  String? currentCode,
  String? openRefused,
  bool withGroups = false,
  String? subtype,
}) {
  final typeAhead = PickerTypeAhead.start();
  return showPageBoundDialog<CatalogItem>(
    context,
    builder: (_) => CatalogPickerDialog(
      withGroups: withGroups,
      type: type,
      org: org,
      initialSearch: initialSearch,
      groupsOnly: groupsOnly,
      choice: choice,
      dataIn: dataIn,
      current: current,
      currentCode: currentCode,
      openRefused: openRefused,
      subtype: subtype,
    ),
  ).whenComplete(typeAhead.stop);
}

/// Opens the chart-of-accounts selection dialog, on the account [current]
/// (its code) when given (see [pickReference]).
Future<AccountMeta?> pickAccount(
  BuildContext context, {
  String initialSearch = '',
  ChoiceRequest? choice,
  String? current,
}) {
  final typeAhead = PickerTypeAhead.start();
  return showPageBoundDialog<AccountMeta>(
    context,
    builder: (_) => AccountPickerDialog(
      initialSearch: initialSearch,
      choice: choice,
      current: current,
    ),
  ).whenComplete(typeAhead.stop);
}

/// Collects the letters typed while a picker is opening, so none is lost.
///
/// The letter that opens a picker («с» in a reference cell) becomes its search
/// text, but the picker appears a few frames later: first an await for the
/// document types, then the route's first frames, while the focus is still on
/// the field or already on the empty route. Without this, a fast «сті» loses
/// «т» and «і» there. From [start] (called by the picker function before its
/// first await) until the picker's search field has the focus, typed characters
/// (and Backspace) are collected here and go into the search: those typed
/// before the picker is built into its initial text ([claim]), later ones
/// straight into its field. No other key is taken: the focused widget still
/// receives the keys (a grid or a field that is already opening a picker
/// ignores them). Enter is the exception: typed in that window (a fast
/// «46.90⏎»), it is kept for the picker, which then chooses from the list for
/// the whole typed text ([enterTyped], [claim]'s `onEnter`).
class PickerTypeAhead {
  PickerTypeAhead._() {
    HardwareKeyboard.instance.addHandler(_onKey);
    // A picker that never shows (a closed form) stops it anyway.
    _timeout = Timer(const Duration(seconds: 3), stop);
  }

  static PickerTypeAhead? _pending;

  /// A picker is opening and collects the letters for its search: what a
  /// loading page would keep ([TypedWhileLoading]) is the picker's.
  static bool get collecting => _pending?._active ?? false;

  /// Starts collecting; a picker function called from another one
  /// ([pickReference] → [pickCatalogItem]) shares the outer collection.
  static PickerTypeAhead start() => _pending ??= PickerTypeAhead._();

  /// What was typed before the picker was built, for its initial search;
  /// the later letters go to [controller] until [focus] has the focus.
  /// `null` when no picker function started a collection.
  static PickerTypeAhead? claim({
    required TextEditingController controller,
    required FocusNode focus,
    required VoidCallback onChanged,
    required VoidCallback onEnter,
  }) {
    final t = _pending;
    if (t == null || !t._active) return null;
    t._controller = controller;
    t._focus = focus..addListener(t._onFocus);
    t._onChanged = onChanged;
    t._onEnter = onEnter;
    return t;
  }

  /// Characters typed so far, before the picker was built.
  String get typed => _typed;
  String _typed = '';

  /// Enter was typed before the picker was built.
  bool get enterTyped => _enterTyped;
  bool _enterTyped = false;
  VoidCallback? _onEnter;
  bool _active = true;
  Timer? _timeout;
  TextEditingController? _controller;
  FocusNode? _focus;
  VoidCallback? _onChanged;

  void stop() {
    if (!_active) return;
    _active = false;
    _timeout?.cancel();
    _focus?.removeListener(_onFocus);
    HardwareKeyboard.instance.removeHandler(_onKey);
    if (identical(_pending, this)) _pending = null;
  }

  /// Once focused, the search field types for itself (on the web, once the
  /// browser has moved its text input there). Until then letters are inserted
  /// into it as they arrive ([TypedIntoField]).
  void _onFocus() {
    if (_focus?.hasFocus ?? false) _handOver();
  }

  void _handOver() {
    final focus = _focus;
    stop();
    if (focus != null) TypedIntoField.begin(focus, atEnd: true);
  }

  bool _onKey(KeyEvent event) {
    if (!_active) return false;
    if (_focus?.hasFocus ?? false) {
      _handOver();
      return false;
    }
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return false;
    final hw = HardwareKeyboard.instance;
    if (hw.isControlPressed || hw.isAltPressed || hw.isMetaPressed) {
      return false;
    }
    if (event.logicalKey == LogicalKeyboardKey.backspace) {
      _edit((text) => text.isEmpty ? text : text.substring(0, text.length - 1));
      return false;
    }
    if (event is KeyDownEvent &&
        (event.logicalKey == LogicalKeyboardKey.enter ||
            event.logicalKey == LogicalKeyboardKey.numpadEnter)) {
      final onEnter = _onEnter;
      if (onEnter != null) {
        onEnter();
      } else {
        _enterTyped = true;
      }
      // The picker's: the field or grid under it must not act on it.
      return true;
    }
    // Printable only: Esc, Enter, Tab and the like carry control
    // characters on some platforms.
    final ch = typedCharacter(event);
    if (ch == null) return false;
    _edit((text) => text + ch);
    return false;
  }

  void _edit(String Function(String text) change) {
    final controller = _controller;
    if (controller == null) {
      _typed = change(_typed);
      return;
    }
    final text = change(controller.text);
    controller.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
    _onChanged?.call();
  }
}

/// Shows a dialog that belongs to the page under it (the picker of a form
/// field): [showAppDialog] with `pageBound` (see [ClosesWithPage]). Clicking
/// outside does not close it, because a stray click would lose the search and
/// the position; Esc and «Скасувати» do.
Future<T?> showPageBoundDialog<T>(
  BuildContext context, {
  required WidgetBuilder builder,
}) => showAppDialog<T>(
  context,
  barrierDismissible: false,
  // The route closes on Esc only if a click outside also closes it, so here the
  // dialog handles Esc itself.
  builder: (context) => Actions(
    actions: {
      DismissIntent: CallbackAction<DismissIntent>(
        onInvoke: (_) => Navigator.of(context).maybePop(),
      ),
    },
    child: Builder(builder: builder),
  ),
);

/// One picker request: the search text, «Показати всі», the sort, and [around],
/// the key of the field's value while nothing is typed: a list longer than one
/// response comes back as the page that contains it.
typedef PickerQuery = ({
  String search,
  bool all,
  GridSort? sort,
  Object? around,
});

/// Shared shell for search-and-pick dialogs: a search box that keeps the focus
/// while ↑/↓ move the selection and Enter confirms; chips for the applied
/// choice conditions and the «Показати всі» switch (Alt+A); and, with
/// [onCreate], «Створити» (Ins, a footer button and a button in an empty list),
/// whose result is chosen immediately.
///
/// It opens on the field's value ([current], [isCurrent]): while the search is
/// empty the cursor is on its row, so Enter without moving keeps the value
/// (BAS). Enter typed before the list for the search arrives waits for it, so
/// the chosen row is the one for the whole typed text.
class PickerScaffold<T> extends StatefulWidget {
  const PickerScaffold({
    super.key,
    required this.title,
    required this.initialSearch,
    required this.load,
    required this.columns,
    required this.emptyFiltered,
    this.searchHint = 'Код, назва або ЄДРПОУ',
    this.rowTextStyle,
    this.sortPrefsId,
    this.serverSort = false,
    this.initialSort,
    this.rowKey,
    this.whyNotSelectable,
    this.isExact,
    this.current,
    this.isCurrent,
    this.onCreate,
    this.onEdit,
    this.editRefused,
    this.createLabel = 'Створити',
  });

  final String title;
  final String initialSearch;
  final Future<ChoicePaged<T>> Function(PickerQuery query) load;
  final List<GridColumn<T>> columns;

  /// What is missing when strict conditions leave nothing: «елементів
  /// довідника «Договори»».
  final String emptyFiltered;
  final String searchHint;
  final TextStyle? Function(BuildContext, T)? rowTextStyle;

  /// `sort.<id>` in `ui.prefs`.
  final String? sortPrefsId;

  /// The server sorts (`orderBy`) while the list does not fit in one response,
  /// so a header click reloads it. The table sorts a complete list itself, by
  /// any column (including references and enums).
  final bool serverSort;
  final GridSort? initialSort;
  final Object? Function(T row)? rowKey;

  /// Why the row cannot be chosen (a parent account), `null` when it can.
  final String? Function(T row)? whyNotSelectable;

  /// Whether the row is exactly what was typed (its code). After a load the
  /// cursor goes to that row, so «361» + Enter takes 361 and not its parent 36,
  /// listed first. With no exact row, it goes to the first row that can be
  /// chosen.
  final bool Function(T row, String search)? isExact;

  /// The key of the field's value ([rowKey] of its row), used to fetch the
  /// server page around it ([PickerQuery.around]); `null` if the field is empty
  /// or holds no key the list knows.
  final Object? current;

  /// Whether the row is the field's value; the cursor goes to it while the
  /// search is empty. If `null`, [current] and [rowKey] decide.
  final bool Function(T row)? isCurrent;

  /// Creates a new value from the search text (a card in a dialog over the
  /// picker) and returns it, or `null` if cancelled; the created value is
  /// chosen. A `null` callback means nothing can be created here.
  final Future<T?> Function(String search)? onCreate;
  final String createLabel;

  /// F2 «Змінити», as in the BAS choice form: opens the card of the row under
  /// the cursor over the picker and returns the saved row (`null` if closed
  /// without saving). The list is then reloaded with the cursor on the same
  /// row, so the accountant can, for example, add the account of an expense
  /// item without leaving the document. If the callback is `null`, rows are not
  /// edited here and F2 chooses, like Enter.
  final Future<T?> Function(T row)? onEdit;

  /// Why F2 does not open the card of a row (the user may not view the items):
  /// F2 tells it under the list, as Ins tells why it does not create.
  final String? editRefused;

  @override
  State<PickerScaffold<T>> createState() => _PickerScaffoldState<T>();
}

class _PickerScaffoldState<T> extends State<PickerScaffold<T>> {
  late final _search = TextEditingController(text: widget.initialSearch);
  PickerTypeAhead? _typeAhead;
  final _searchFocus = FocusNode(debugLabel: 'picker-search');

  /// The dialog's own node: the dialog's keys work while it or a node below it
  /// has the focus.
  final _dialogFocus = FocusNode(debugLabel: 'picker', skipTraversal: true);
  final _tableKey = GlobalKey<DenseTableState<T>>();

  /// The table's node: an empty list is not a Tab stop, so the first Tab from
  /// the search reaches «Створити» inside it.
  final _tableFocus = FocusNode(debugLabel: 'picker-table');
  Timer? _debounce;
  List<T> _items = const [];

  /// The last response holds every matching row (no server paging).
  bool _complete = false;
  List<ChoiceApplied> _applied = const [];
  bool _all = false;

  /// Why «Створити» cannot run here: the reason the last response gave for
  /// `create` among the list's commands (`catalog.list … availableActions`: a
  /// missing right); `null` if it can. The button stays in place, disabled with
  /// the reason, and Ins shows it.
  String? _createRefused;

  /// A response has had soft conditions, so «Показати всі» stays offered after
  /// lifting them.
  bool _softSeen = false;
  late GridSort? _sort = widget.initialSort;
  Object? _error;
  String? _notice;
  bool _loading = true;
  bool _creating = false;
  int _requestSeq = 0;

  /// Enter came while the list for the typed text was still on its way: it
  /// chooses once that list is there ([_placeCursor]).
  bool _chooseWhenLoaded = false;

  @override
  void initState() {
    super.initState();
    // Letters typed after the opening one but before the picker was built
    // (PickerTypeAhead); the search continues with them.
    _typeAhead = PickerTypeAhead.claim(
      controller: _search,
      focus: _searchFocus,
      onChanged: () => _onSearchChanged(_search.text),
      onEnter: () => _chooseWhenLoaded = true,
    );
    _chooseWhenLoaded = _typeAhead?.enterTyped ?? false;
    final typed = _typeAhead?.typed ?? '';
    if (typed.isNotEmpty) _search.text += typed;
    _search.selection = TextSelection.collapsed(offset: _search.text.length);
    _dialogFocus.addListener(_refocusSearch);
    unawaited(_reload());
  }

  /// A click outside the picker does not close it ([showPageBoundDialog]) but
  /// takes the focus from the search field (a text field drops focus on a tap
  /// outside). This returns the keyboard to the search, so typing, ↑ ↓, Enter
  /// and Ins keep working.
  void _refocusSearch() {
    if (_dialogFocus.hasFocus || _touch) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _dialogFocus.hasFocus) return;
      if (!(ModalRoute.of(context)?.isCurrent ?? false)) return;
      _searchFocus.requestFocus();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  @override
  void dispose() {
    _typeAhead?.stop();
    _debounce?.cancel();
    _search.dispose();
    _searchFocus.dispose();
    _dialogFocus.dispose();
    _tableFocus.dispose();
    super.dispose();
  }

  /// [placeCursor]: after the load put the cursor on the row the user most
  /// likely wants (see [PickerScaffold.isExact]); a re-sort keeps it on
  /// the same row instead.
  Future<void> _reload({bool placeCursor = true}) async {
    final seq = ++_requestSeq;
    setState(() => _loading = true);
    try {
      final search = _search.text.trim();
      final page = await widget.load((
        search: search,
        all: _all,
        sort: _sort,
        around: search.isEmpty ? widget.current : null,
      ));
      if (!mounted || seq != _requestSeq) return;
      setState(() {
        _items = page.items;
        _loadedSearch = search;
        _complete = page.items.length >= page.total;
        _applied = page.applied;
        _createRefused = page.actions.isEnabled(StandardCommand.create.id)
            ? null
            : (page.actions.reasonOf(StandardCommand.create.id) ??
                  'Недостатньо прав для створення');
        _softSeen = _softSeen || page.hasSoft || page.relaxed;
        _error = null;
        _notice = null;
        _loading = false;
      });
      if (placeCursor || _chooseWhenLoaded) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted || seq != _requestSeq) return;
          if (placeCursor) _placeCursor(search);
          // A pending Enter takes a row only from the list for the whole typed
          // text: letters typed after this load started wait for their own
          // list.
          if (_chooseWhenLoaded && !_searchPending) {
            _chooseWhenLoaded = false;
            _choose(_tableKey.currentState?.selected ?? -1);
          }
        });
      }
    } on Object catch (e) {
      if (!mounted || seq != _requestSeq) return;
      setState(() {
        _error = e;
        _loading = false;
        _chooseWhenLoaded = false;
      });
    }
  }

  bool _isCurrent(T row) {
    final isCurrent = widget.isCurrent;
    if (isCurrent != null) return isCurrent(row);
    final current = widget.current;
    final rowKey = widget.rowKey;
    return current != null && rowKey != null && rowKey(row) == current;
  }

  void _placeCursor(String search) {
    final table = _tableKey.currentState;
    if (table == null || _items.isEmpty) return;
    bool selectable(int i) => widget.whyNotSelectable?.call(_items[i]) == null;
    final order = table.displayOrder;
    final exact = widget.isExact;
    final target = [
      if (search.isEmpty) ...order.where((i) => _isCurrent(_items[i])),
      if (exact != null && search.isNotEmpty)
        ...order.where((i) => selectable(i) && exact(_items[i], search)),
      ...order.where(selectable),
    ];
    if (target.isNotEmpty) table.select(target.first);
  }

  /// Whether the list on screen is not yet the one for the search text: a
  /// reload is due (the pause after typing) or in flight, or the text changed
  /// since the list was requested.
  bool get _searchPending =>
      (_debounce?.isActive ?? false) ||
      _loading ||
      _search.text.trim() != _loadedSearch;

  /// The search text of the list on screen.
  String? _loadedSearch;

  void _onSearchChanged(String _) {
    _debounce?.cancel();
    _debounce = Timer(DsDuration.searchDebounce, () => unawaited(_reload()));
  }

  bool get _canShowAll => _softSeen;

  void _toggleAll() {
    if (!_canShowAll) return;
    setState(() => _all = !_all);
    unawaited(_reload());
  }

  void _onSort(GridSort? sort) {
    _sort = sort;
    unawaited(_reload(placeCursor: false));
  }

  /// After a click (a column header, a chip, the empty space) the focus may
  /// have left the dialog's nodes: a click outside the search field drops
  /// its focus to the route. It goes back to the search field, so ↑/↓,
  /// Enter, Alt+A and typing act on the list again; the cursor stays on its
  /// row. A click on a row keeps the focus in the table.
  void _keepFocus(PointerUpEvent _) {
    if (_touch) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && !_dialogFocus.hasFocus) _searchFocus.requestFocus();
    });
  }

  /// Set once a row is chosen and the picker is closing, so that a second
  /// choice from the same gesture (a finger's tap that opens a row, then its
  /// double tap) does not pop the page underneath.
  bool _chosen = false;

  void _choose(int index) {
    if (_chosen || index < 0 || index >= _items.length) return;
    final row = _items[index];
    final why = widget.whyNotSelectable?.call(row);
    if (why != null) {
      setState(() => _notice = why);
      return;
    }
    _chosen = true;
    Navigator.of(context).pop(row);
  }

  /// «Створити»: opens the card over the picker with the typed text as the
  /// name; the saved item is chosen, so it lands in the field immediately. Esc
  /// in the card returns here, to the search field. [byKey] means Ins was
  /// pressed: what is typed right after it belongs to the card and goes into
  /// «Назва» rather than into the search here ([TypedWhileLoading.opening]).
  Future<void> _create({bool byKey = false}) async {
    final create = widget.onCreate;
    if (create == null || _creating) return;
    if (_createRefused case final why?) {
      setState(() => _notice = why);
      return;
    }
    if (byKey) TypedWhileLoading.opening();
    _creating = true;
    try {
      final created = await create(_search.text.trim());
      // The page may have changed meanwhile: the picker is gone too.
      if (!mounted) return;
      if (created != null) {
        Navigator.of(context).pop(created);
        return;
      }
      _searchFocus.requestFocus();
      // On web and desktop a field that regains the focus selects all its text;
      // move the caret to the end, so the next key continues the typed text
      // instead of replacing it.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        _search.selection = TextSelection.collapsed(
          offset: _search.text.length,
        );
      });
    } on Object catch (e) {
      if (!mounted) return;
      setState(() => _notice = 'Не вдалося створити: ${describeError(e)}');
    } finally {
      _creating = false;
    }
  }

  KeyEventResult _onSearchKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final table = _tableKey.currentState;
    if (table == null) return KeyEventResult.ignored;
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.arrowDown) {
      table.moveSelection(1);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowUp) {
      table.moveSelection(-1);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      // With a fast «34567890⏎», Enter takes the row for the whole number, not
      // the row highlighted in the list for its first digits.
      if (_searchPending) {
        _chooseWhenLoaded = true;
      } else {
        _choose(table.selected);
      }
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  bool _editing = false;

  /// Whether the picker is used by touch: the search then takes the focus only
  /// when tapped or holding typed text, so the on-screen keyboard does not
  /// cover the list after every tap, and the key legend is hidden.
  bool get _touch => InputModeScope.of(context) == InputMode.touch;

  /// F2: the card of the row under the cursor ([PickerScaffold.onEdit]).
  Future<void> _edit() async {
    final edit = widget.onEdit;
    final index = _tableKey.currentState?.selected ?? -1;
    if (edit == null || _editing || index < 0 || index >= _items.length) {
      return;
    }
    if (widget.editRefused case final why?) {
      setState(() => _notice = why);
      return;
    }
    _editing = true;
    try {
      final saved = await edit(_items[index]);
      if (!mounted) return;
      if (saved != null) await _reload(placeCursor: false);
    } on Object catch (e) {
      if (!mounted) return;
      setState(() => _notice = 'Не вдалося відкрити: ${describeError(e)}');
    } finally {
      _editing = false;
    }
  }

  /// F2 in the table: «Змінити» when the rows are edited here.
  KeyEventResult _onTableKey(KeyEvent event, int selected) {
    if (event is! KeyDownEvent ||
        event.logicalKey != LogicalKeyboardKey.f2 ||
        widget.onEdit == null) {
      return KeyEventResult.ignored;
    }
    unawaited(_edit());
    return KeyEventResult.handled;
  }

  /// Alt+A anywhere in the dialog is «Показати всі». It also matches the
  /// physical key, so it works with the Ukrainian layout (logical «ф»). Ins is
  /// «Створити», in the search field and in the table.
  KeyEventResult _onDialogKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final hw = HardwareKeyboard.instance;
    if (widget.onCreate != null && AppCommands.isCreate(event)) {
      unawaited(_create(byKey: true));
      return KeyEventResult.handled;
    }
    if (event.logicalKey == LogicalKeyboardKey.f2 &&
        widget.onEdit != null &&
        !hw.isControlPressed &&
        !hw.isAltPressed &&
        !hw.isShiftPressed &&
        !hw.isMetaPressed) {
      unawaited(_edit());
      return KeyEventResult.handled;
    }
    if (!hw.isAltPressed || hw.isControlPressed || hw.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    if (event.physicalKey == PhysicalKeyboardKey.keyA ||
        event.logicalKey == LogicalKeyboardKey.keyA) {
      _toggleAll();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  String get _emptyText {
    if (_loading) return 'Завантаження…';
    if (_applied.isEmpty) return 'Нічого не знайдено';
    final filtered = 'Немає ${widget.emptyFiltered}, що відповідають відбору.';
    if (_canShowAll && !_all) {
      return '$filtered Зніміть м\'який відбір: '
          '${AppCommands.withKey(context, '«Показати всі»', const SingleActivator(LogicalKeyboardKey.keyA, alt: true))}.';
    }
    // Only the form's organization narrows the list («Графіки роботи» in a new
    // database), so there is no form field to check: the catalog has no items
    // for the organization yet.
    if (_applied.every((a) => !a.strict || _isScope(a.param))) {
      if (_loadedSearch?.isNotEmpty ?? false) return 'Нічого не знайдено';
      final org = _applied.where((a) => a.param == r'$org').firstOrNull;
      final of = org == null || org.value.isEmpty
          ? ''
          : ' організації «${org.value}»';
      final create = widget.onCreate == null
          ? ''
          : ' Створіть перший: '
                '${AppCommands.withKey(context, '«${widget.createLabel}»', AppCommands.create)}.';
      return 'Немає ${widget.emptyFiltered}$of.$create';
    }
    return '$filtered Відбір задають заповнені поля форми — '
        'перевірте їх.';
  }

  /// A condition of the place, not of a field of the form: the
  /// organization, items rather than groups.
  static bool _isScope(String param) =>
      param == r'$org' || param == r'$isGroup';

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final touch = _touch;
    // The legend of the keys is the keyboard's: a finger sees only what
    // went wrong.
    final legend = AppCommands.byInput(
      context,
      keys:
          '↑↓ — вибір, Enter — обрати, '
          '${widget.onCreate == null ? '' : '${AppCommands.createKey} — створити, '}'
          '${widget.onEdit == null ? '' : 'F2 — змінити, '}'
          'клацання на заголовку — сортування, '
          'Esc — скасувати',
      touch: '',
    );
    _tableFocus.skipTraversal = _items.isEmpty;
    // Up to 1100 px or 80 % of the width, 85 % of the height.
    return Focus(
      focusNode: _dialogFocus,
      onKeyEvent: _onDialogKey,
      child: Listener(
        onPointerUp: _keepFocus,
        child: AppDialog(
          key: const Key('picker-dialog'),
          title: widget.title,
          size: DialogSize.large,
          dividers: false,
          footer: legend.isEmpty && _notice == null
              ? null
              : Text(
                  _notice ?? legend,
                  key: const Key('picker-footer'),
                  style: _notice == null
                      ? theme.textTheme.bodySmall
                      : theme.textTheme.bodySmall?.copyWith(
                          color: theme.colorScheme.error,
                        ),
                  overflow: TextOverflow.ellipsis,
                  maxLines: 2,
                ),
          dismissAutofocus: false,
          actions: [
            // F2 of the keyboard: a finger has the button.
            // `action:picker-edit`, `action:picker-create`: the tooltip of a
            // refusal around the button hides its key from the semantics.
            if (touch && widget.onEdit != null)
              withSemanticsId(
                'action:picker-edit',
                Tooltip(
                  message: widget.editRefused ?? '',
                  child: OutlinedButton.icon(
                    key: const Key('picker-edit'),
                    onPressed: widget.editRefused == null
                        ? () => unawaited(_edit())
                        : null,
                    icon: const Icon(Icons.edit_outlined),
                    label: const Text('Змінити'),
                  ),
                ),
              ),
            if (widget.onCreate != null)
              withSemanticsId(
                'action:picker-create',
                Tooltip(
                  message: _createRefused ?? '',
                  child: OutlinedButton.icon(
                    key: const Key('picker-create'),
                    onPressed: _createRefused == null
                        ? () => unawaited(_create())
                        : null,
                    icon: const Icon(Icons.add),
                    label: Text(
                      AppCommands.withKey(
                        context,
                        widget.createLabel,
                        AppCommands.create,
                      ),
                    ),
                  ),
                ),
              ),
          ],
          primary: DialogPrimary.button(
            key: const Key('picker-choose'),
            onPressed: () => _choose(_tableKey.currentState?.selected ?? -1),
            label: const Text('Обрати'),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Focus(
                onKeyEvent: _onSearchKey,
                // `field:search`: the agent types into the search by it
                child: withSemanticsId(
                  'field:search',
                  DsSearchField(
                    key: const Key('picker-search'),
                    controller: _search,
                    focusNode: _searchFocus,
                    // A finger: the screen keyboard only for typed text.
                    autofocus: !touch || _search.text.isNotEmpty,
                    // The search opens with the letters typed into the field or
                    // cell, and the next one is appended after them.
                    selectAllOnFocus: false,
                    onChanged: _onSearchChanged,
                    label: 'Пошук',
                    hint: widget.searchHint,
                  ),
                ),
              ),
              if (_applied.isNotEmpty || _canShowAll) ...[
                const SizedBox(height: DsSpace.md),
                _ChoiceChips(
                  applied: _applied,
                  showAllOffered: _canShowAll,
                  showAll: _all,
                  onToggleAll: _toggleAll,
                ),
              ],
              const SizedBox(height: DsSpace.md),
              BusyBar(busy: _loading),
              Expanded(
                child: _error != null
                    ? ErrorPanel(error: _error!, onRetry: _reload)
                    : DenseTable<T>(
                        key: _tableKey,
                        focusNode: _tableFocus,
                        // A picker's keyboard stays in its search: after a
                        // header click it goes back there ([_keepFocus]).
                        headerTakesKeyboard: false,
                        columns: widget.columns,
                        rows: _items,
                        rowTextStyle: widget.rowTextStyle,
                        emptyText: _emptyText,
                        emptyChild:
                            widget.onCreate == null ||
                                _loading ||
                                _createRefused != null
                            ? null
                            : _EmptyCreate(
                                text: _emptyText,
                                label: widget.createLabel,
                                onCreate: () => unawaited(_create()),
                              ),
                        onActivate: (i, _) => _choose(i),
                        onKey: _onTableKey,
                        sortPrefsId: widget.sortPrefsId,
                        sort: _sort,
                        onSortChanged: widget.serverSort && !_complete
                            ? _onSort
                            : null,
                        rowKey: widget.rowKey,
                      ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The empty list of a picker that can create: why it is empty, plus
/// «Створити». Tab reaches the button from the search field.
class _EmptyCreate extends StatelessWidget {
  const _EmptyCreate({
    required this.text,
    required this.label,
    required this.onCreate,
  });

  final String text;
  final String label;
  final VoidCallback onCreate;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            text,
            textAlign: TextAlign.center,
            style: TextStyle(color: scheme.onSurfaceVariant),
          ),
          const SizedBox(height: 12),
          FilledButton.icon(
            key: const Key('picker-create-empty'),
            onPressed: onCreate,
            icon: const Icon(Icons.add),
            label: Text(
              AppCommands.withKey(context, label, AppCommands.create),
            ),
          ),
        ],
      ),
    );
  }
}

abstract final class _PickerKeys {
  /// Alt+A is «Показати всі» (matched by the physical key too,
  /// [_PickerScaffoldState]).
  static const showAll = SingleActivator(LogicalKeyboardKey.keyA, alt: true);
}

/// «Відбір: Організація = … · Контрагент = …» and «Показати всі».
class _ChoiceChips extends StatelessWidget {
  const _ChoiceChips({
    required this.applied,
    required this.showAllOffered,
    required this.showAll,
    required this.onToggleAll,
  });

  final List<ChoiceApplied> applied;
  final bool showAllOffered;
  final bool showAll;
  final VoidCallback onToggleAll;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return Wrap(
      key: const Key('picker-choice'),
      spacing: 6,
      runSpacing: 4,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        Text('Відбір:', style: theme.textTheme.bodySmall),
        for (final a in applied)
          Tooltip(
            message: a.strict
                ? 'Обов\'язковий відбір за полями форми'
                : 'Типовий відбір: «Показати всі» знімає його',
            child: Chip(
              key: ValueKey('choice-chip:${a.param}'),
              visualDensity: VisualDensity.compact,
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
              avatar: Icon(
                a.strict ? Icons.lock_outline : Icons.filter_alt_outlined,
                // The size of a chip's avatar box.
                size: DsSize.iconSm,
              ),
              label: Text(a.display),
              side: a.strict
                  ? null
                  : BorderSide(color: scheme.outline, style: BorderStyle.solid),
              backgroundColor: a.strict
                  ? scheme.secondaryContainer
                  : scheme.surface,
            ),
          ),
        if (showAllOffered)
          DsCheckboxField.inline(
            key: const Key('picker-show-all'),
            label: AppCommands.withKey(
              context,
              'Показати всі',
              _PickerKeys.showAll,
            ),
            value: showAll,
            onChanged: (_) => onToggleAll(),
          ),
      ],
    );
  }
}

/// A picker dialog while its metadata loads.
class _PickerLoading extends StatelessWidget {
  const _PickerLoading();

  @override
  Widget build(BuildContext context) {
    return const AppDialog.frame(
      key: Key('picker-loading'),
      child: LoadingIndicator(),
    );
  }
}

class CatalogPickerDialog extends ConsumerWidget {
  const CatalogPickerDialog({
    super.key,
    required this.type,
    this.org,
    this.initialSearch = '',
    this.groupsOnly = false,
    this.choice,
    this.dataIn,
    this.current,
    this.currentCode,
    this.openRefused,
    this.withGroups = false,
    this.subtype,
  });

  final String type;
  final String? org;
  final String initialSearch;
  final bool groupsOnly;

  /// The items of one type of a subtyped catalog ([FieldMeta.subtype]):
  /// listed and created.
  final String? subtype;

  /// Lists groups with items, and both can be chosen: for a field that accepts
  /// a group ([FieldMeta.choosesGroups]). The server's choice parameters of the
  /// field decide what is listed.
  final bool withGroups;

  /// Why the cards of [type] do not open for the user: F2 tells it.
  final String? openRefused;

  /// The item (id) the field holds: the dialog opens on it.
  final String? current;

  /// The code of the item a `codeOf` field holds: the dialog opens on it.
  final String? currentCode;

  /// Context of the form field; the server applies its choice parameters.
  final ChoiceRequest? choice;

  /// A fixed filter by the data of the items (`catalog.list {dataIn}`).
  final Map<String, List<Object?>>? dataIn;

  /// The `<id>` of the dialog's `sort.<id>` key in `ui.prefs`.
  static String sortPrefsIdOf(String type) => 'picker.$type';

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final metaValue = ref.watch(catalogTypeProvider(type));
    // Wait for the metadata: without it the organization filter of an
    // orgScoped catalog is unknown and other organizations' items would
    // flash in the list.
    if (metaValue.isLoading && !metaValue.hasValue) {
      return const _PickerLoading();
    }
    final meta = metaValue.value;
    final api = ref.watch(apiProvider);
    final title = groupsOnly
        ? 'Вибір групи: ${meta?.labelPlural ?? type}'
        : 'Вибір: ${meta?.labelPlural ?? type}';
    final prefsId = sortPrefsIdOf(type);
    final columns = catalogColumns(meta);
    // «Створити» needs a creatable catalog (and a group, a hierarchical one).
    // The card gets the field's context, so its strict conditions fill the new
    // item (`catalog.new`).
    final open = ref.watch(catalogCardOpenerProvider);
    final canCreate =
        open != null &&
        meta != null &&
        meta.creatable &&
        (!groupsOnly || meta.hierarchical);
    // Only these keys go to the server's `orderBy`; the table sorts by the
    // others itself (a stored client sort, e.g. «Вид», is not sent).
    final serverKeys = {
      for (final c in columns)
        if (c.sortKey != null) c.sortKey!,
    };
    return PickerScaffold<CatalogItem>(
      title: title,
      initialSearch: initialSearch,
      searchHint: catalogSearchHint(meta),
      emptyFiltered: 'елементів довідника «${meta?.labelPlural ?? type}»',
      serverSort: true,
      sortPrefsId: prefsId,
      initialSort: readGridSort(ref, prefsId),
      rowKey: (i) => i.id,
      current: current,
      isCurrent: currentCode == null ? null : (i) => i.code == currentCode,
      load: (q) async {
        final page = await api.catalogList(
          type: type,
          org: (meta?.orgScoped ?? false) ? org : null,
          search: q.search,
          groupsOnly: groupsOnly,
          limit: 200,
          choice: groupsOnly ? null : choice,
          choiceAll: q.all,
          dataIn: dataIn,
          orderBy: serverKeys.contains(q.sort?.key) ? q.sort?.key : null,
          ascending: q.sort?.ascending ?? true,
          around: q.around?.toString(),
          subtype: subtype,
        );
        final items = [
          for (final i in page.items)
            if (!i.deletionMark &&
                (groupsOnly ? i.isGroup : withGroups || !i.isGroup))
              i,
        ];
        return ChoicePaged(
          items: items,
          // If every row came, hidden groups and deleted items do not count
          // towards the total.
          total: page.items.length >= page.total ? items.length : page.total,
          applied: page.applied,
          relaxed: page.relaxed,
          actions: page.actions,
        );
      },
      columns: columns,
      isExact: (i, search) => i.code.toLowerCase() == search.toLowerCase(),
      createLabel: groupsOnly ? 'Створити групу' : 'Створити',
      onCreate: canCreate
          ? (search) => open(context, (
              type: type,
              id: null,
              org: choice?.org ?? org,
              choice: groupsOnly ? null : choice,
              initialName: search,
              isGroup: groupsOnly,
              subtype: subtype,
            ))
          : null,
      // F2: the card of the item over the picker (a group too).
      onEdit: open != null && meta != null
          ? (item) => open(context, (
              type: type,
              id: item.id,
              org: choice?.org ?? org,
              choice: null,
              initialName: null,
              isGroup: item.isGroup,
              subtype: null,
            ))
          : null,
      editRefused: openRefused,
    );
  }
}

class DocumentPickerDialog extends ConsumerWidget {
  const DocumentPickerDialog({
    super.key,
    this.type,
    this.org,
    this.initialSearch = '',
    this.choice,
    this.current,
  });

  /// Type to choose from; `null` lists documents of every type.
  final DocumentTypeMeta? type;
  final String? org;
  final String initialSearch;

  /// Context of the form field; the server applies its choice parameters.
  final ChoiceRequest? choice;

  /// The document (id) the field holds: the cursor goes to it when it is
  /// in the list.
  final String? current;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final api = ref.watch(apiProvider);
    final type = this.type;
    return PickerScaffold<DocListItem>(
      title: type == null ? 'Вибір документа' : 'Вибір: ${type.labelPlural}',
      initialSearch: initialSearch,
      searchHint: 'Номер, контрагент або коментар',
      emptyFiltered: type == null
          ? 'документів'
          : 'документів «${type.labelPlural}»',
      sortPrefsId: 'picker.doc.${type?.code ?? 'all'}',
      rowKey: (d) => d.id,
      current: current,
      load: (q) async {
        final page = await api.docList(
          org: org,
          types: type == null ? null : [type.code],
          search: q.search,
          limit: 200,
          choice: choice,
          choiceAll: q.all,
        );
        return ChoicePaged(
          items: [
            for (final d in page.items)
              if (!d.deletionMark) d,
          ],
          total: page.total,
          applied: page.applied,
          relaxed: page.relaxed,
        );
      },
      columns: [
        GridColumn(
          role: ColumnRole.date,
          label: 'Дата',
          value: (d) => Fmt.date(d.date),
          id: 'date',
        ),
        if (type == null)
          GridColumn(
            label: 'Вид документа',
            value: (d) => d.typeLabel,
            flex: 2,
            id: 'type',
          ),
        GridColumn(
          role: ColumnRole.code,
          label: DocNumber.label,
          value: (d) => d.number,
          id: 'number',
        ),
        GridColumn(
          label: 'Контрагент',
          value: (d) => d.counterparty ?? '',
          flex: 3,
          id: 'counterparty',
        ),
        GridColumn(
          role: ColumnRole.amount,
          label: 'Сума',
          value: (d) => Fmt.amountIn(d.total, d.currency),
          id: 'total',
        ),
        GridColumn(
          role: ColumnRole.code,
          label: 'Стан',
          value: (d) => d.status.label,
          id: 'status',
        ),
      ],
    );
  }
}

class AccountPickerDialog extends ConsumerWidget {
  const AccountPickerDialog({
    super.key,
    this.initialSearch = '',
    this.choice,
    this.current,
  });

  final String initialSearch;

  /// The account (code) the field holds: the dialog opens on it.
  final String? current;

  /// Context of the form field; the server limits the accounts by its
  /// choice parameters (`$account`, `$leaf`) and returns their parents with
  /// `selectable: false`.
  final ChoiceRequest? choice;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final api = ref.watch(apiProvider);
    final scheme = Theme.of(context).colorScheme;
    final kinds = ref.watch(subcontoKindsProvider).value ?? const {};
    return PickerScaffold<AccountMeta>(
      title: 'Вибір рахунку',
      initialSearch: initialSearch,
      searchHint: 'Номер або назва рахунку',
      emptyFiltered: 'рахунків',
      sortPrefsId: 'picker.account',
      rowKey: (a) => a.code,
      current: current,
      isExact: (a, search) => a.code == search,
      load: (q) async {
        final list = await api.accounts(search: q.search, choice: choice);
        return ChoicePaged(items: list, total: list.length);
      },
      whyNotSelectable: (a) => a.selectable
          ? null
          : 'Рахунок ${a.code} не можна обрати для цього поля: '
                'оберіть один із його субрахунків.',
      rowTextStyle: (context, a) => !a.selectable
          ? TextStyle(color: scheme.onSurfaceVariant)
          : a.parentCode == null
          ? const TextStyle(fontWeight: DsFontWeight.strong)
          : null,
      columns: [
        GridColumn(
          role: ColumnRole.code,
          label: 'Рахунок',
          value: (a) => a.code,
          // Chart order (28, 281, 30), not numeric.
          sortValue: (a) => a.code,
          id: 'code',
        ),
        GridColumn(label: 'Назва', value: (a) => a.name, flex: 4, id: 'name'),
        GridColumn(
          role: ColumnRole.code,
          label: 'Вид',
          value: (a) => _accountKindShort(a.kind),
          id: 'kind',
        ),
        GridColumn(
          label: 'Аналітика',
          // «Контрагенти, Договори», not the kind codes.
          value: (a) =>
              [for (final k in a.subconto) kinds[k]?.label ?? k].join(', '),
          flex: 2,
          id: 'subconto',
        ),
      ],
    );
  }
}

/// «А» — активний, «П» — пасивний, «АП» — активно-пасивний (the chart's
/// own abbreviations, in Cyrillic).
String _accountKindShort(String kind) => switch (kind) {
  'A' => 'А',
  'P' => 'П',
  'AP' => 'АП',
  _ => kind,
};
