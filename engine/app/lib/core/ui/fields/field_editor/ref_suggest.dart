part of 'field_editor.dart';

/// What the list under a reference field searches: the field (a `ref` or an
/// `account`), the organization of the form, the choice conditions of the form
/// at the time of the search and a fixed filter on item data.
typedef RefSuggestTarget = ({
  FieldMeta meta,
  String? org,
  ChoiceRequestBuilder? choice,
  Map<String, List<Object?>>? dataIn,
});

/// The list under a reference field or a reference cell of a table
/// ([RefSuggestList]), with the same logic for both.
///
/// The host owns the text field ([text]) and its focus. The controller searches
/// after a pause in typing, keeps the cursor, shows the list above or below the
/// field ([anchor]) and handles the keys of the open list ([handleKey]): ↑ ↓
/// move the cursor; Enter takes the row under it (an Enter typed before the
/// list for the whole text arrived waits for it and takes only a real match);
/// Tab takes the match and lets the key pass on; Esc or Alt+↑ close; Backspace
/// on an empty text closes; Ins is «Створити» (an Ins typed before the list
/// arrived also waits, because the list says whether the catalog creates
/// items); F4 opens the full picker. Every change of [text] while the list is
/// open searches again, including a character the host typed into it itself (a
/// key that came before the text field had the focus), so no typed character is
/// lost.
///
/// A list opened without typed text has no cursor until ↑ ↓: Enter (or Tab)
/// there takes nothing, the list closes and [onPass] lets the host move on, as
/// Enter on an unchanged field does (Enter through an empty optional field
/// neither picks the first item nor opens a card). A filled field opens the
/// same list ([open] with its `current` value): the value is under the cursor
/// if it is among the rows, so the user sees what is chosen; Enter still moves
/// on without a change, and ↓ moves down from it (a reference field in a grid
/// behaves the same, empty or filled).
///
/// The host decides what a choice does: [onChoose] gets the row, [onCreate] and
/// [onOpenPicker] get the typed text, each after the list has closed.
/// [onClosed] follows every close (the host shows its value again).
class RefSuggestController extends ChangeNotifier {
  RefSuggestController({
    required this.text,
    required this.onChoose,
    required this.onCreate,
    required this.onOpenPicker,
    this.onClosed,
    this.onPass,
  }) {
    text.addListener(_onText);
  }

  /// The text field of the host: the typed search while the list is open.
  final TextEditingController text;

  /// A row was taken, either by Enter or a click ([advance] is `true`: the host
  /// moves on to the next field or cell) or by Tab ([advance] is `false`: the
  /// Tab moves on by itself).
  final void Function(RefSuggestion row, {required bool advance}) onChoose;

  /// «Створити „текст“»: the host opens the quick card ([createItem]).
  final ValueChanged<String> onCreate;

  /// «Відкрити список» (F4): the full picker with the typed text.
  final ValueChanged<String> onOpenPicker;
  final VoidCallback? onClosed;

  /// Enter in a list with nothing under the cursor (opened without typing, the
  /// cursor not moved): the list has closed ([onClosed] came first), and the
  /// host moves on to the next field or cell without a change.
  final VoidCallback? onPass;

  final _link = LayerLink();
  final _portal = OverlayPortalController();
  final _anchorKey = GlobalKey(debugLabel: 'ref-suggest-anchor');

  RefSuggestTarget? _target;
  ProviderContainer? _container;

  /// The typed text while the list is open; `null` when the list is closed.
  String? _query;
  List<RefSuggestion> _rows = const [];
  int? _total;
  String? _error;

  /// The text the rows on screen were found for.
  String? _loadedQuery;
  bool _loading = false;
  bool _canCreate = false;

  /// Why «Створити» cannot run from this field (the user may not create objects
  /// of its kind: `refAccess`, [RefAccessScope]); `null` if it can. The row
  /// stays in the list, muted, with the reason; Ins and a click show the reason
  /// in a snack bar over [_host].
  String? _createRefused;
  BuildContext? _host;

  /// The position under the cursor; [_noCursor] if there is none (a list opened
  /// without typing, before ↑ ↓, on an empty field or on a value that is not
  /// among the rows).
  int _cursor = 0;

  /// The value of the field that the list was opened on ([open]); `null` for an
  /// empty field.
  Object? _current;
  static const _noCursor = -1;

  /// ↑ or ↓ moved the cursor since the list opened.
  bool _moved = false;
  int _seq = 0;
  Timer? _debounce;
  bool _disposed = false;

  /// Enter arrived before the list for the typed text: it takes the match under
  /// the cursor once that list is there.
  bool _enterPending = false;

  /// Ins came before the list for the typed text (and with it the answer
  /// whether the catalog creates items): «Створити» follows that list, with
  /// the text typed by then.
  bool _createPending = false;

  /// The group of the list's tap region: a text field in it keeps its
  /// focus when a row is clicked.
  Object get tapGroup => _link;

  bool get isOpen => _query != null;

  /// The typed text, trimmed.
  String get query => _query?.trim() ?? '';

  /// «Створити» is offered: the catalog creates items and the app has a
  /// card for them.
  bool get canCreate => _canCreate;

  /// Opens the list under the field for [query]; the field shows the query with
  /// the caret at its end. [current] is the value of the field: without typed
  /// text, the cursor goes to it once the rows arrive, if it is among them.
  void open(
    BuildContext context,
    RefSuggestTarget target,
    String query, {
    Object? current,
  }) {
    _target = target;
    _current = current;
    _container = ProviderScope.containerOf(context, listen: false);
    _host = context;
    final access = RefAccessScope.peek(context);
    final type = target.meta.refType;
    _createRefused = access.canCreate(type)
        ? null
        : (access.reasonOf(type) ?? 'Недостатньо прав для створення');
    _query = query;
    if (text.text != query) {
      text.value = TextEditingValue(
        text: query,
        selection: TextSelection.collapsed(offset: query.length),
      );
    }
    _rows = const [];
    _total = null;
    _error = null;
    _loadedQuery = null;
    _moved = false;
    _cursor = query.trim().isEmpty ? _noCursor : 0;
    _enterPending = false;
    _createPending = false;
    _portal.show();
    notifyListeners();
    unawaited(_load());
  }

  /// Closes the list; [onClosed] follows.
  void close() {
    if (!isOpen) return;
    _debounce?.cancel();
    _seq++;
    _enterPending = false;
    _createPending = false;
    _query = null;
    _loading = false;
    if (_portal.isShowing) _portal.hide();
    notifyListeners();
    onClosed?.call();
  }

  void _onText() {
    if (!isOpen || text.text == _query) return;
    _query = text.text;
    notifyListeners();
    _debounce?.cancel();
    _debounce = Timer(DsDuration.suggestDebounce, () => unawaited(_load()));
  }

  /// The rows on screen are not yet the ones for the typed text.
  bool get _pending =>
      (_debounce?.isActive ?? false) || _loading || query != _loadedQuery;

  Future<void> _load() async {
    if (!isOpen) return;
    final q = query;
    final seq = ++_seq;
    _loading = true;
    notifyListeners();
    try {
      final found = await _suggest(q);
      if (_disposed || seq != _seq || !isOpen) return;
      _rows = found.rows;
      _total = found.total;
      _canCreate = found.canCreate;
      _error = null;
      _loadedQuery = q;
      _loading = false;
      // The most exact match comes first (the server ranks them); with no match
      // the cursor is on «Створити» (or «Відкрити список»). Without typed text
      // nothing is under the cursor until ↑ ↓, and Enter moves on ([onPass]).
      final first = found.rows.indexWhere((r) => r.selectable);
      _cursor = q.isEmpty && !_moved
          ? _currentIn(found.rows)
          : found.exact >= 0
          ? found.exact
          : (first >= 0 ? first : found.rows.length);
      notifyListeners();
      if (_createPending && !_pending) {
        _createPending = false;
        // Ins came while the list was on its way.
        if (_canCreate && _createRefused == null) {
          TypedWhileLoading.opening();
        }
        _enterPending = false;
        _create();
      } else if (_enterPending && !_pending) {
        _enterPending = false;
        // A waiting Enter takes only a real match: it never opens a card.
        if (_cursor >= 0 && _cursor < _rows.length) _choose(_cursor);
      }
    } on Object catch (err) {
      if (_disposed || seq != _seq || !isOpen) return;
      _rows = const [];
      _total = null;
      _error = describeError(err);
      _loadedQuery = q;
      _loading = false;
      _enterPending = false;
      _createPending = false;
      _cursor = q.isEmpty && !_moved ? _noCursor : 0;
      notifyListeners();
    }
  }

  /// The position of the value the list was opened on among [rows];
  /// [_noCursor] when the field is empty or the value is not there.
  int _currentIn(List<RefSuggestion> rows) {
    final current = _current;
    if (current == null || '$current'.isEmpty) return _noCursor;
    final at = rows.indexWhere(
      (r) => r.selectable && isSameChoice(r.id, current),
    );
    return at < 0 ? _noCursor : at;
  }

  /// Up to [RefSuggestList.maxRows] values for [query], by the same server
  /// search and choice conditions the picker uses.
  Future<({List<RefSuggestion> rows, int? total, bool canCreate, int exact})>
  _suggest(String query) async {
    const max = RefSuggestList.maxRows;
    final target = _target!;
    final container = _container!;
    final meta = target.meta;
    final api = container.read(apiProvider);
    final request = target.choice?.call();
    if (meta.kind == FieldKind.account) {
      final all = await api.accounts(search: query, choice: request);
      final at = all.indexWhere((a) => a.selectable && a.code == query);
      // The exact account is shown even when it is far down the list.
      final shown = [
        if (at >= max) all[at],
        ...all.take(at >= max ? max - 1 : max),
      ];
      return (
        rows: [
          for (final a in shown)
            RefSuggestion(
              id: a.code,
              display: a.name,
              title: '${a.code} ${a.name}',
              selectable: a.selectable,
            ),
        ],
        total: all.length,
        canCreate: false,
        exact: at < 0 ? -1 : shown.indexWhere((a) => a.code == query),
      );
    }
    // A catalog item code (`codeOf`): the rows come from the catalog and the
    // value is the item's code; the item whose code is typed exactly goes under
    // the cursor («ie» ⏎ gives IE Ірландія).
    if (meta.codeOf case final codeOf?) {
      final page = await api.catalogList(
        type: codeOf,
        search: query,
        limit: max * 3,
      );
      final items = [
        for (final i in page.items)
          if (!i.deletionMark && !i.isGroup && i.code.isNotEmpty) i,
      ];
      final typed = query.trim().toUpperCase();
      final at = items.indexWhere((i) => i.code.toUpperCase() == typed);
      final shown = [
        if (at >= max) items[at],
        ...items.take(at >= max ? max - 1 : max),
      ];
      return (
        rows: [
          for (final i in shown)
            RefSuggestion(
              id: i.code,
              display: i.code,
              title: '${i.code} ${i.name}',
            ),
        ],
        total: page.items.length >= page.total ? items.length : page.total,
        canCreate: false,
        exact: at < 0 ? -1 : shown.indexWhere((i) => i.code == items[at].code),
      );
    }
    final type = meta.refType;
    if (type == null) {
      return (
        rows: const <RefSuggestion>[],
        total: null,
        canCreate: false,
        exact: -1,
      );
    }
    List<DocumentTypeMeta> docTypes;
    try {
      docTypes = await container.read(documentTypesProvider.future);
    } on Object {
      docTypes = const [];
    }
    final docType = docTypes.where((t) => t.code == type).firstOrNull;
    if (type == FieldMeta.anyDocumentRef ||
        docType != null ||
        meta.refKind == FieldMeta.documentRefKind) {
      final page = await api.docList(
        org: target.org,
        types: docType == null ? null : [docType.code],
        search: query,
        limit: max * 2,
        choice: request,
      );
      final docs = [
        for (final d in page.items)
          if (!d.deletionMark) d,
      ].take(max);
      return (
        rows: [
          for (final d in docs)
            RefSuggestion(
              id: d.id,
              display: documentDisplay(d.typeLabel, d.number, d.date),
              detail: d.counterparty ?? '',
            ),
        ],
        total: page.total,
        canCreate: false,
        exact: -1,
      );
    }
    final catalog = await container.read(catalogTypeProvider(type).future);
    final page = await api.catalogList(
      type: type,
      org: (catalog?.orgScoped ?? false) ? target.org : null,
      search: query,
      limit: max * 3,
      choice: request,
      dataIn: target.dataIn,
      subtype: meta.subtype,
    );
    // A field that accepts a group also lists the groups that the choice
    // conditions keep.
    final items = [
      for (final i in page.items)
        if (!i.deletionMark && (meta.choosesGroups || !i.isGroup)) i,
    ];
    // The item as the field will show it: by the presentation of its
    // catalog («31.09 Виробництво інших меблів»).
    final template = catalog?.presentation;
    String shown(CatalogItem i) => i.presentedBy(template);
    // What tells namesakes apart: the code and the fields that
    // characterize the item (`summary`: ЄДРПОУ of a counterparty).
    String detail(CatalogItem i) => [
      if (!shown(i).contains(i.code)) i.code,
      // As the columns of the list show them: the label of an enumeration
      // value, the name of a reference, a formatted number.
      for (final f in catalog?.fields ?? const <FieldMeta>[])
        if (f.summary) displayFieldValue(f, i.data),
    ].where((s) => s.isNotEmpty && s != i.display).join(' · ');
    return (
      rows: [
        for (final i in items.take(max))
          RefSuggestion(id: i.id!, display: shown(i), detail: detail(i)),
      ],
      total: page.items.length >= page.total ? items.length : page.total,
      canCreate:
          catalog != null &&
          catalog.creatable &&
          container.read(catalogCardOpenerProvider) != null,
      exact: -1,
    );
  }

  /// The quick card of a new item of the target's catalog, named [name], over
  /// [context] (`showAppCard` of the app's card opener). Returns the saved item
  /// as a row of the list, or `null` if cancelled.
  Future<RefSuggestion?> createItem(BuildContext context, String name) async {
    final target = _target;
    final type = target?.meta.refType;
    final open = _container?.read(catalogCardOpenerProvider);
    if (target == null || type == null || open == null) return null;
    final request = target.choice?.call();
    final saved = await open(context, (
      type: type,
      id: null,
      org: request?.org ?? target.org,
      choice: request,
      initialName: name,
      isGroup: false,
      subtype: target.meta.subtype,
    ));
    final id = saved?.id;
    if (id == null) return null;
    final catalog = await _container?.read(catalogTypeProvider(type).future);
    return RefSuggestion(
      id: id,
      display: saved!.presentedBy(catalog?.presentation),
    );
  }

  void _choose(int index, {bool advance = true}) {
    if (index < 0 || index >= _rows.length) return;
    final row = _rows[index];
    if (!row.selectable) return;
    close();
    onChoose(row, advance: advance);
  }

  void _create() {
    if (!_canCreate) return;
    final name = query;
    close();
    if (_createRefused case final why?) {
      final host = _host;
      if (host != null && host.mounted) showInfoSnack(host, why);
      return;
    }
    onCreate(name);
  }

  void _openPicker() {
    final q = query;
    close();
    onOpenPicker(q);
  }

  /// Enter, or a click, at cursor position [index]: a match, «Створити» or
  /// «Відкрити список».
  void _activate(int index) {
    if (index < 0) {
      close();
      onPass?.call();
    } else if (index < _rows.length) {
      _choose(index);
    } else if (_canCreate && index == _rows.length) {
      _create();
    } else {
      _openPicker();
    }
  }

  /// The keys of the open list; `null` if the key is not the list's (the text
  /// field and the form take it). Tab takes the match under the cursor (or
  /// closes the list) and returns [KeyEventResult.ignored], so the host moves
  /// on.
  KeyEventResult? handleKey(KeyEvent event) {
    if (!isOpen || event is KeyUpEvent) return null;
    final hw = HardwareKeyboard.instance;
    final key = event.logicalKey;
    final plain = !hw.isControlPressed && !hw.isAltPressed && !hw.isMetaPressed;
    final positions = _rows.length + (_canCreate ? 1 : 0) + 1;
    if (plain && key == LogicalKeyboardKey.arrowDown) {
      _moved = true;
      _cursor = (_cursor + 1).clamp(0, positions - 1);
      notifyListeners();
      return KeyEventResult.handled;
    }
    if (plain && key == LogicalKeyboardKey.arrowUp) {
      _moved = true;
      _cursor = (_cursor - 1).clamp(0, positions - 1);
      notifyListeners();
      return KeyEventResult.handled;
    }
    if (event is! KeyDownEvent) return null;
    if (plain && key == LogicalKeyboardKey.backspace && text.text.isEmpty) {
      // Nothing left to delete: the list closes, the value stays.
      close();
      return KeyEventResult.handled;
    }
    if ((plain && key == LogicalKeyboardKey.escape) ||
        (key == LogicalKeyboardKey.arrowUp && hw.isAltPressed)) {
      close();
      return KeyEventResult.handled;
    }
    final create = AppCommands.isCreate(event);
    if (!plain && !create) {
      // Ctrl+V, Ctrl+A, Ctrl+← belong to the text field; Ctrl+S, Ctrl+Enter
      // belong to the form: the list closes, and the field keeps its value. The
      // key for a new element, Alt+= included, is the list's own.
      if (_isFormCommand(event)) close();
      return null;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      if (text.text.trim().isEmpty && !_moved) {
        // Nothing typed, nothing under the cursor: Enter moves on. Text typed a
        // moment ago, whose list has not arrived yet, is a different case:
        // Enter waits for that list below.
        _activate(_noCursor);
      } else if (_pending) {
        _enterPending = true;
      } else {
        _activate(_cursor);
      }
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.tab) {
      if (!_pending &&
          _cursor >= 0 &&
          _cursor < _rows.length &&
          _rows[_cursor].selectable) {
        _choose(_cursor, advance: false);
      } else {
        close();
      }
      return KeyEventResult.ignored;
    }
    if (create) {
      if (_pending) {
        _createPending = true;
      } else {
        // What is typed right after Ins goes into «Назва» of the card, not into
        // this field (`TypedWhileLoading.opening`).
        if (_canCreate && _createRefused == null) {
          TypedWhileLoading.opening();
        }
        _create();
      }
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.f4 && !hw.isShiftPressed) {
      _openPicker();
      return KeyEventResult.handled;
    }
    return null;
  }

  /// [child] (the text field) with the list under it: above it when there is no
  /// room below, right-aligned when there is no room to the right. The list is
  /// in the overlay, so the edges of a table or a card never clip it.
  ///
  /// The list stays inside the window and above the on-screen keyboard
  /// (`MediaQuery.viewInsets`): it is never wider than the window, its left
  /// edge never goes outside it, and when the room above or below the field is
  /// shorter than the list, the matches scroll while «Створити» and «Відкрити
  /// список» stay visible ([RefSuggestList.maxHeight]). On a phone
  /// ([DsBreakpoint.isPhone]) the list is as wide as the screen less a margin
  /// on each side, not [RefSuggestList.minWidth] regardless of the screen. A
  /// header field and a table cell share this logic.
  Widget anchor({required Widget child}) => TapRegion(
    groupId: _link,
    child: CompositedTransformTarget(
      link: _link,
      child: OverlayPortal(
        controller: _portal,
        overlayChildBuilder: (context) =>
            ListenableBuilder(listenable: this, builder: (c, _) => _list(c)),
        child: KeyedSubtree(key: _anchorKey, child: child),
      ),
    ),
  );

  /// Where in the window the list may appear: within its overlay (the area of
  /// the page right of the side menu, or the window in a dialog), inside the
  /// window and above the on-screen keyboard.
  static Rect _areaOf(BuildContext overlayContext) {
    final window = Offset.zero & MediaQuery.sizeOf(overlayContext);
    final keyboard = MediaQuery.viewInsetsOf(overlayContext).bottom;
    final visible = Rect.fromLTRB(
      window.left,
      window.top,
      window.right,
      math.max(window.top, window.bottom - keyboard),
    );
    final overlay = Overlay.maybeOf(overlayContext)?.context.findRenderObject();
    if (overlay is! RenderBox || !overlay.hasSize) return visible;
    final box = overlay.localToGlobal(Offset.zero) & overlay.size;
    final both = box.intersect(visible);
    return both.isEmpty ? visible : both;
  }

  Widget _list(BuildContext overlayContext) {
    final target = _target;
    if (target == null || !isOpen) return const SizedBox.shrink();
    final geometry = _suggestGeometry(
      field: switch (_anchorKey.currentContext?.findRenderObject()) {
        final RenderBox box when box.hasSize =>
          box.localToGlobal(Offset.zero) & box.size,
        _ => null,
      },
      area: _areaOf(overlayContext),
      phone: DsBreakpoint.isPhone(MediaQuery.sizeOf(overlayContext).width),
      rows: _rows.length,
    );
    final above = geometry.above;
    return Positioned(
      left: 0,
      top: 0,
      child: CompositedTransformFollower(
        link: _link,
        showWhenUnlinked: false,
        targetAnchor: above ? Alignment.topLeft : Alignment.bottomLeft,
        followerAnchor: above ? Alignment.bottomLeft : Alignment.topLeft,
        offset: Offset(geometry.dx, above ? -DsSpace.xxs : DsSpace.xxs),
        child: TapRegion(
          groupId: _link,
          child: SizedBox(
            width: geometry.width,
            child: RefSuggestList(
              key: ValueKey('ref-suggest:${target.meta.name}'),
              rows: _rows,
              cursor: _cursor,
              query: _query ?? '',
              loading: _loading,
              canCreate: _canCreate,
              createRefused: _createRefused,
              total: _total,
              error: _error,
              maxHeight: geometry.maxHeight,
              onRow: _choose,
              onCreate: _create,
              onOpenList: _openPicker,
            ),
          ),
        ),
      ),
    );
  }

  @override
  void dispose() {
    _disposed = true;
    _debounce?.cancel();
    text.removeListener(_onText);
    super.dispose();
  }
}

/// Where the list under a reference field goes ([RefSuggestController.anchor]):
/// [above] the field or under it, its [width], the offset [dx] of its left edge
/// from the left edge of the field, and its maximum height.
typedef _SuggestGeometry = ({
  bool above,
  double width,
  double dx,
  double maxHeight,
});

/// Places the list under the field at [field] (in window coordinates; `null` if
/// not laid out yet) inside [area], the part of the window where the overlay of
/// the list is visible and the on-screen keyboard is not, for a list of [rows]
/// matches. [phone] means the window is phone-sized.
///
/// As on the desktop, the list goes under the field, or above it when the room
/// below is shorter than the list and the room above is longer. It is at least
/// [RefSuggestList.minWidth] wide, and its right edge aligns with the right
/// edge of the field when it does not fit to the right. It is also never wider
/// than the area less a margin on each side and never extends past the left
/// edge of the area (otherwise the side menu of a phone covers the left of the
/// list). On a phone it takes the width of the area less the margins. It is at
/// most as tall as the room it is in.
_SuggestGeometry _suggestGeometry({
  required Rect? field,
  required Rect area,
  required bool phone,
  required int rows,
}) {
  const margin = DsSpace.md;
  final room = math.max(0.0, area.width - 2 * margin);
  if (field == null) {
    return (
      above: false,
      width: math.min(RefSuggestList.minWidth, room),
      dx: 0,
      maxHeight: math.max(RefSuggestList.minHeight, area.height),
    );
  }
  // On a phone the list takes the width of the screen, so its rows stay
  // readable even under a narrow table cell, and it never goes off the screen.
  final width = phone
      ? room
      : math.min(math.max(field.width, RefSuggestList.minWidth), room);
  final below = area.bottom - field.bottom;
  final over = field.top - area.top;
  final above = below < RefSuggestList.heightOf(rows) && over > below;
  var left = field.left;
  if (left + width > area.right - margin) left = field.right - width;
  left = left.clamp(
    area.left + margin,
    math.max(area.left + margin, area.right - margin - width),
  );
  return (
    above: above,
    width: width,
    dx: left - field.left,
    maxHeight: math.max(
      RefSuggestList.minHeight,
      (above ? over : below) - DsSpace.xxs,
    ),
  );
}
