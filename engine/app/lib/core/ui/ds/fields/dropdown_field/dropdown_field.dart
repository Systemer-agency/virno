import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../input_mode/finger_long_press/finger_long_press.dart';
import '../../../input_mode/input_mode.dart';
import '../../../overflow_text/overflow_text.dart';
import '../../grid/grid_style.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_colors.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../field_style.dart';
import '../read_view.dart';
import '../field_text/field_text.dart';
import 'type_ahead.dart';

/// A choice from a short fixed list, in a field box (a metadata enum, a year, a
/// form…).
///
/// Keyboard: the focus never leaves the field, even while its list is open:
/// * typing a letter picks the next variant that starts with the typed letters
///   (as a `<select>` does); in the open list it moves the cursor; a space
///   among the typed letters is part of the search too;
/// * F4, Alt+↓ or Space open the list; Enter opens it only when the field is
///   empty and has no empty variant «—». On a filled field, or an empty one
///   that may stay empty, Enter moves to the next field, as in every field;
/// * in the open list ↑/↓, PgUp/PgDn, Home/End move the cursor, which starts on
///   the current value; Enter or Tab take the variant under it and move to the
///   next field, Space takes it and stays; Esc, F4 or Alt+↑ close the list and
///   keep the value;
/// * Shift+F4 clears a field that has an empty variant.
///
/// The list is not a route: no focus moves into it, so, unlike with the Flutter
/// dropdown menu in the browser, typing does not reach the page under it and
/// Enter needs no arrow key first.
///
/// A variant of the open list is `option:<value>` in the semantics tree
/// ([optionIdOf]).
///
/// A variant with an explanation ([optionHint]: what a contract kind means and
/// its norm) shows it at the bottom of the open list while the cursor is on the
/// variant (moved by the keys or the mouse alike), and as the variant's tooltip
/// on hover. A finger neither hovers nor moves the cursor before it chooses, so
/// a long press on the variant shows the explanation at the bottom of the list,
/// and a tap on a variant that cannot be chosen shows the reason there; the
/// list stays open.
class DsDropdownField<T> extends StatefulWidget {
  const DsDropdownField({
    super.key,
    required this.items,
    required this.onChanged,
    this.value,
    this.label,
    this.hint,
    this.disabledHint,
    this.errorText,
    this.helperText,
    this.focusNode,
    this.autofocus = false,
    this.optionHint,
  });

  /// The variants; the text of an item (its `Text` child) is what typing
  /// matches.
  final List<DropdownMenuItem<T>> items;

  /// `null` makes the field disabled.
  final ValueChanged<T?>? onChanged;

  /// The value shown. A choice made in the field shows immediately; a new
  /// [value] from outside replaces it. No key that changes with the value is
  /// needed (such a key would rebuild the field and drop its focus after every
  /// choice).
  final T? value;
  final String? label;
  final String? hint;

  /// Shown when the field is disabled and has no value.
  final String? disabledHint;
  final String? errorText;
  final String? helperText;
  final FocusNode? focusNode;
  final bool autofocus;

  /// The explanation of a variant (none if `null` or empty); see the class
  /// docs.
  final String? Function(T? value)? optionHint;

  /// Key of the open list (tests find its variants under it).
  static const listKey = Key('ds-dropdown-list');

  /// Key of the explanation at the bottom of the open list.
  static const hintKey = Key('ds-dropdown-hint');

  /// Height of a variant in the list.
  static const double itemHeight = DsSize.control;

  /// The list shows up to this many variants, the rest scrolls.
  static const int visibleItems = 10;

  /// Letters typed within this time form one search («ус» finds «Услуги»).
  static const typeAheadWindow = Duration(milliseconds: 1000);

  @override
  State<DsDropdownField<T>> createState() => _DsDropdownFieldState<T>();
}

class _DsDropdownFieldState<T> extends State<DsDropdownField<T>> {
  final _portal = OverlayPortalController();
  final _link = LayerLink();
  final _anchorKey = GlobalKey();
  final _scroll = ScrollController();
  FocusNode? _ownFocus;
  late T? _value = widget.value;

  /// The variant under the cursor of the open list.
  int _cursor = -1;

  /// A variant that cannot be chosen and was tapped with a finger: the bottom
  /// of the list says why until the cursor moves.
  int? _told;
  final _typeAhead = TypeAhead(window: DsDropdownField.typeAheadWindow);

  /// Geometry of the open list, measured when it opens.
  double _menuWidth = 0;
  double _menuHeight = 0;
  bool _menuUp = false;

  FocusNode get _focus => widget.focusNode ?? (_ownFocus ??= FocusNode());
  bool get _enabled => widget.onChanged != null;
  bool get _open => _portal.isShowing;
  List<DropdownMenuItem<T>> get _items => widget.items;

  int get _selected => _items.indexWhere((i) => i.value == _value);

  String? _hintOf(int i) {
    if (i < 0 || i >= _items.length) return null;
    final h = widget.optionHint?.call(_items[i].value);
    return h == null || h.trim().isEmpty ? null : h;
  }

  /// Some variant has an explanation: the open list keeps room for it.
  bool get _hasHints =>
      widget.optionHint != null &&
      Iterable<int>.generate(_items.length).any((i) => _hintOf(i) != null);

  @override
  void initState() {
    super.initState();
    _focus.addListener(_onFocus);
  }

  @override
  void didUpdateWidget(DsDropdownField<T> old) {
    super.didUpdateWidget(old);
    if (old.focusNode != widget.focusNode) {
      (old.focusNode ?? _ownFocus)?.removeListener(_onFocus);
      _focus.addListener(_onFocus);
    }
    if (old.value != widget.value) _value = widget.value;
    if (_cursor >= _items.length) _cursor = _items.length - 1;
    if (!_enabled && _open) _portal.hide();
  }

  @override
  void dispose() {
    _focus.removeListener(_onFocus);
    _ownFocus?.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _onFocus() {
    if (!_focus.hasFocus && _open) _close();
    // The border follows the focus.
    if (mounted) setState(() {});
  }

  /// The text of [item] that typing matches. The value is the last resort: a
  /// code (`fop.declaration`) is not a label (a journal's type filter would
  /// read «Вид документа fop_declaration»).
  static String _labelOf(DropdownMenuItem<Object?> item) =>
      _textOf(item.child) ?? item.value?.toString() ?? '';

  /// The text of an item: what the field shows, a screen reader reads and a
  /// typed letter looks for. It is found through a wrapper too (`OverflowText`
  /// or `Tooltip` of a long label, `Padding`, `Row` with an icon).
  static String? _textOf(Widget? w, [int depth = 0]) {
    if (w == null || depth > 6) return null;
    return switch (w) {
      Text() => w.data ?? w.textSpan?.toPlainText(),
      DsFieldText() => w.text,
      OverflowText() => w.text,
      RichText() => w.text.toPlainText(),
      Tooltip() => _textOf(w.child, depth + 1),
      Padding() => _textOf(w.child, depth + 1),
      Align() => _textOf(w.child, depth + 1),
      SizedBox() => _textOf(w.child, depth + 1),
      Flexible() => _textOf(w.child, depth + 1),
      Semantics() => _textOf(w.child, depth + 1),
      DefaultTextStyle() => _textOf(w.child, depth + 1),
      Flex() =>
        w.children
            .map((c) => _textOf(c, depth + 1))
            .whereType<String>()
            .firstOrNull,
      _ => null,
    };
  }

  bool _canPick(int i) => i >= 0 && i < _items.length && _items[i].enabled;

  // --- the list ------------------------------------------------------------

  void _openList() {
    if (!_enabled || _open || _items.isEmpty) return;
    final anchor = _anchorKey.currentContext?.findRenderObject() as RenderBox?;
    final overlay =
        Overlay.maybeOf(context)?.context.findRenderObject() as RenderBox?;
    if (anchor == null || overlay == null || !anchor.hasSize) return;
    final top = anchor.localToGlobal(Offset.zero, ancestor: overlay).dy;
    // The screen keyboard (still open after a text field) covers the
    // bottom of the window.
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    final below =
        overlay.size.height - keyboard - top - anchor.size.height - DsSpace.md;
    final above = top - DsSpace.md;
    final wanted =
        math.min(_items.length, DsDropdownField.visibleItems) *
            DsDropdownField.itemHeight +
        2 * DsSpace.xs +
        (_hasHints ? DsSize.dropdownHint : 0);
    _menuUp = below < wanted && above > below;
    _menuHeight = math.max(
      DsDropdownField.itemHeight + (_hasHints ? DsSize.dropdownHint : 0),
      math.min(wanted, _menuUp ? above : below),
    );
    // The list is as wide as its longest variant (up to the right edge of
    // the window), not cut to the width of the field: «Частково в
    // оподатковуваних о…».
    final left = anchor.localToGlobal(Offset.zero, ancestor: overlay).dx;
    final room = overlay.size.width - left - DsSpace.md;
    _menuWidth = math.max(
      anchor.size.width,
      math.min(_widestItem(context) + 2 * DsSpace.md + DsSpace.xs, room),
    );
    final selected = _selected;
    _cursor = _canPick(selected) ? selected : _nextPickable(-1, 1);
    _told = null;
    _typeAhead.reset();
    if (!_focus.hasFocus) _focus.requestFocus();
    setState(_portal.show);
    WidgetsBinding.instance.addPostFrameCallback((_) => _revealCursor());
  }

  /// The width of the longest variant text in the style of the list.
  double _widestItem(BuildContext context) {
    final style = DsFieldStyle.textOf(context)
        .copyWith(fontWeight: DsFontWeight.strong);
    var widest = 0.0;
    for (final item in _items) {
      final child = item.child;
      final text = child is Text ? child.data : null;
      if (text == null || text.isEmpty) continue;
      final painter = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        maxLines: 1,
      )..layout();
      widest = math.max(widest, painter.width);
      painter.dispose();
    }
    return widest;
  }

  void _close() {
    if (!_open) return;
    setState(_portal.hide);
  }

  /// The first variant that can be chosen from [from] in [step] direction.
  int _nextPickable(int from, int step) {
    for (var i = from + step; i >= 0 && i < _items.length; i += step) {
      if (_canPick(i)) return i;
    }
    return from;
  }

  void _moveCursor(int to) {
    final target = to.clamp(0, _items.length - 1);
    var i = target;
    if (!_canPick(i)) {
      final step = target >= _cursor ? 1 : -1;
      i = _nextPickable(target, step);
      if (!_canPick(i)) i = _nextPickable(target, -step);
    }
    if (!_canPick(i)) return;
    setState(() {
      _cursor = i;
      _told = null;
    });
    _revealCursor();
  }

  /// The list scrolls so that the variant under the cursor is shown whole,
  /// with the padding of the list around the first and the last one.
  void _revealCursor() {
    if (!_scroll.hasClients || _cursor < 0) return;
    const h = DsDropdownField.itemHeight;
    const pad = DsSpace.xs;
    final pos = _scroll.position;
    final top = _cursor * h;
    if (top < pos.pixels) {
      _scroll.jumpTo(top);
    } else if (top + h + 2 * pad > pos.pixels + pos.viewportDimension) {
      _scroll.jumpTo(
        math.min(
          pos.maxScrollExtent,
          top + h + 2 * pad - pos.viewportDimension,
        ),
      );
    }
  }

  /// Takes variant [i]: the field shows it and [DsDropdownField.onChanged]
  /// receives it, even if it is already the value, because a choice is a
  /// commit.
  void _pick(int i, {bool notifySame = true}) {
    if (!_canPick(i)) return;
    final item = _items[i];
    final changed = item.value != _value;
    setState(() {
      _value = item.value;
      _cursor = i;
    });
    if (changed || notifySame) {
      item.onTap?.call();
      widget.onChanged?.call(item.value);
    }
  }

  /// Moves the focus on from the field after a choice, after the frame that
  /// shows the choice. A field that the choice adds right after this one
  /// («Банківський рахунок» after «Вид: банківський рахунок») is then the next
  /// field, and the field after it keeps its place (the focus must not go to
  /// the box that the new field replaced and lose the amount typed there).
  void _goOn(FocusNode node, {bool back = false}) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !node.hasPrimaryFocus) return;
      back ? node.previousFocus() : node.nextFocus();
    });
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  /// Letters are being typed: the last one came within
  /// [DsDropdownField.typeAheadWindow], so a space continues the search
  /// instead of opening the list or taking the variant.
  bool get _typing => _typeAhead.typing;

  /// Typed letters pick the next variant whose text starts with them; repeating
  /// one letter cycles through the variants that start with it.
  int? _match(String ch) => _typeAhead.match(
    ch,
    [for (final item in _items) _labelOf(item)],
    current: _open ? _cursor : _selected,
    canPick: _canPick,
  );

  static bool _printable(String? ch) {
    if (ch == null || ch.runes.length != 1 || ch.trim().isEmpty) return false;
    final code = ch.runes.single;
    return code >= 0x20 && code != 0x7f && (code < 0x80 || code > 0x9f);
  }

  // --- keys --------------------------------------------------------------------

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    if (!_enabled) return KeyEventResult.ignored;
    final hw = HardwareKeyboard.instance;
    final key = event.logicalKey;
    final alt = hw.isAltPressed;
    final ctrl = hw.isControlPressed || hw.isMetaPressed;
    final shift = hw.isShiftPressed;
    final enter =
        key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter;
    if (_open) return _onListKey(node, event, key, alt: alt, ctrl: ctrl);
    if (ctrl) return KeyEventResult.ignored; // Ctrl+S, Ctrl+Enter: the form
    // A space while letters are being typed is a letter of the search («Виплата
    // д» → «Виплата дивідендів»), as in a `<select>`.
    if (!alt && key == LogicalKeyboardKey.space && _typing) {
      final i = _match(' ');
      if (i != null) _pick(i, notifySame: false);
      return KeyEventResult.handled;
    }
    if ((key == LogicalKeyboardKey.f4 && !shift) ||
        (alt && key == LogicalKeyboardKey.arrowDown) ||
        (!alt && key == LogicalKeyboardKey.space)) {
      _openList();
      return KeyEventResult.handled;
    }
    if (alt) return KeyEventResult.ignored;
    if (key == LogicalKeyboardKey.f4 && shift) {
      final empty = _items.indexWhere((i) => i.value == null);
      if (_canPick(empty)) _pick(empty, notifySame: false);
      return KeyEventResult.handled;
    }
    if (enter) {
      // An empty field opens its list, unless it may stay empty (it has the
      // variant «—»): then Enter moves on immediately, as on an empty optional
      // reference field. An opened list would take a second Enter on «—»,
      // making a list field of a form («Відсоток оплати за стажем» of a sick
      // leave) a two-Enter stop where every other field takes one.
      final mayStayEmpty = _canPick(_items.indexWhere((i) => i.value == null));
      if (_value == null && !mayStayEmpty) {
        _openList();
      } else {
        node.nextFocus();
      }
      return KeyEventResult.handled;
    }
    final ch = event.character;
    if (_printable(ch)) {
      final i = _match(ch!);
      if (i != null) _pick(i, notifySame: false);
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  KeyEventResult _onListKey(
    FocusNode node,
    KeyEvent event,
    LogicalKeyboardKey key, {
    required bool alt,
    required bool ctrl,
  }) {
    if (ctrl) {
      // A form command (Ctrl+S, Ctrl+Enter) closes the list and is passed on.
      _close();
      return KeyEventResult.ignored;
    }
    const page = DsDropdownField.visibleItems - 1;
    switch (key) {
      case LogicalKeyboardKey.escape || LogicalKeyboardKey.f4:
        _close();
        return KeyEventResult.handled;
      case LogicalKeyboardKey.arrowUp when alt:
        _close();
        return KeyEventResult.handled;
      case LogicalKeyboardKey.arrowDown:
        _moveCursor(_nextPickable(_cursor, 1));
        return KeyEventResult.handled;
      case LogicalKeyboardKey.arrowUp:
        _moveCursor(_nextPickable(_cursor, -1));
        return KeyEventResult.handled;
      case LogicalKeyboardKey.pageDown:
        _moveCursor(_cursor + page);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.pageUp:
        _moveCursor(_cursor - page);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.home:
        _moveCursor(0);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.end:
        _moveCursor(_items.length - 1);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        // Takes the variant and moves to the next field, as a choice in a
        // reference field does, so a date typed right after it goes into the
        // next field instead of being lost in the list.
        _pick(_cursor);
        _close();
        _goOn(node);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.space when _typing:
        // A space among the typed letters moves the cursor on.
        final i = _match(' ');
        if (i != null) _moveCursor(i);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.space:
        _pick(_cursor);
        _close();
        return KeyEventResult.handled;
      case LogicalKeyboardKey.tab:
        // Takes the variant and moves to the next field (Shift+Tab: the
        // previous one), as Enter does.
        _pick(_cursor);
        _close();
        _goOn(node, back: HardwareKeyboard.instance.isShiftPressed);
        return KeyEventResult.handled;
    }
    final ch = event.character;
    if (!alt && _printable(ch)) {
      final i = _match(ch!);
      if (i != null) _moveCursor(i);
      return KeyEventResult.handled;
    }
    return KeyEventResult.handled;
  }

  // --- build ---------------------------------------------------------------------

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final style = DsFieldStyle.textOf(context);
    final selected = _selected;
    final Widget content;
    if (selected >= 0) {
      // A plain label too long for the field is whole on hover («Не є об'єктом
      // оподаткування (ст. 196, п. 186.2–186.3 ПКУ)»).
      content = switch (_items[selected].child) {
        Text(:final data?, :final style) => OverflowText(data, style: style),
        final child => child,
      };
    } else if (!_enabled && widget.disabledHint != null) {
      content = Text(
        widget.disabledHint!,
        style: style.copyWith(color: Theme.of(context).hintColor),
      );
    } else if (widget.hint != null) {
      content = Text(
        widget.hint!,
        style: style.copyWith(color: Theme.of(context).hintColor),
      );
    } else {
      // With no value and no placeholder, the field still keeps its line (and
      // so its height).
      content = const SizedBox(height: DsLineHeight.body);
    }
    final field = InputDecorator(
      key: _anchorKey,
      isFocused: _focus.hasFocus,
      isEmpty: false,
      decoration: DsFieldStyle.labelled(
        context,
        widget.label,
        InputDecoration(
          errorText: widget.errorText,
          helperText: widget.helperText,
          // A list that cannot be changed still says its value: it looks like any
          // other read-only field (grey, in full ink), only its arrow is pale.
          // In the read view there is no list to open, so no arrow either.
          suffixIcon: !_enabled && DsReadView.of(context)
              ? null
              : Icon(
                  _open ? DsIcons.caretUp : DsIcons.caretDown,
                  size: DsSize.dropdownIcon,
                  color: _enabled
                      ? scheme.onSurfaceVariant
                      : scheme.onSurface.withValues(alpha: DsOpacity.disabled),
                ),
        ),
      ).readOnly(context, when: !_enabled),
      child: DefaultTextStyle(
        style: style,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        softWrap: false,
        child: content,
      ),
    );
    // The node is focusable and reports when it is focused (the [Focus] below
    // would, but its node is excluded). With the semantics tree on (web, a
    // screen reader), DOM focus follows Tab onto the field, and DOM focus put
    // on the field (by a screen reader or a test harness) focuses it, so F4 /
    // Alt+↓ / Space reach it.
    return Semantics(
      button: true,
      enabled: _enabled,
      expanded: _open,
      focusable: _enabled,
      focused: _focus.hasFocus,
      onFocus: _enabled ? _focus.requestFocus : null,
      label: widget.label,
      value: selected >= 0 ? _labelOf(_items[selected]) : null,
      onTap: _enabled ? _toggle : null,
      excludeSemantics: true,
      child: Focus(
        focusNode: _focus,
        autofocus: widget.autofocus,
        canRequestFocus: _enabled,
        skipTraversal: !_enabled,
        onKeyEvent: _onKey,
        child: TapRegion(
          groupId: this,
          onTapOutside: (_) => _close(),
          child: OverlayPortal(
            controller: _portal,
            overlayChildBuilder: _menu,
            child: CompositedTransformTarget(
              link: _link,
              child: MouseRegion(
                cursor: _enabled
                    ? SystemMouseCursors.click
                    : SystemMouseCursors.basic,
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: _enabled ? _toggle : null,
                  child: field,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  void _toggle() {
    if (_open) {
      _close();
    } else {
      _focus.requestFocus();
      _openList();
    }
  }

  /// Wraps [row], variant [i] of the open list, so that a long press with a
  /// finger shows its explanation at the bottom of the list.
  Widget _explainedByFinger(int i, Widget row) => _hintOf(i) == null
      ? row
      // The mouse keeps its click, held or not.
      : FingerLongPress(
          behavior: HitTestBehavior.opaque,
          onLongPressStart: (_) => setState(() => _told = i),
          child: row,
        );

  /// The open list with the explanation of the variant under the cursor
  /// below it, when the variants have explanations.
  Widget _withHint(BuildContext context, Widget list) {
    if (!_hasHints) return list;
    final scheme = Theme.of(context).colorScheme;
    final hint =
        (_told != null
            ? _hintOf(_told!)
            : _cursor >= 0
            ? _hintOf(_cursor)
            : _hintOf(_selected)) ??
        '';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(child: list),
        Divider(height: 1, thickness: 1, color: scheme.outlineVariant),
        SizedBox(
          key: DsDropdownField.hintKey,
          height: DsSize.dropdownHint - 1,
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: DsSpace.md,
              vertical: DsSpace.sm,
            ),
            child: Text(
              hint,
              maxLines: 3,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: DsFontSize.caption,
                color: scheme.onSurfaceVariant,
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _menu(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final style = DsFieldStyle.textOf(context);
    final cursorColor = GridStyle.of(context).selectionColor(focused: true);
    return CompositedTransformFollower(
      link: _link,
      showWhenUnlinked: false,
      targetAnchor: _menuUp ? Alignment.topLeft : Alignment.bottomLeft,
      followerAnchor: _menuUp ? Alignment.bottomLeft : Alignment.topLeft,
      offset: Offset(0, _menuUp ? -DsSpace.xxs : DsSpace.xxs),
      child: Align(
        alignment: _menuUp ? Alignment.bottomLeft : Alignment.topLeft,
        child: TapRegion(
          groupId: this,
          // The list is for the mouse; the keys stay with the field.
          child: ExcludeFocus(
            child: SizedBox(
              key: DsDropdownField.listKey,
              width: _menuWidth,
              height: _menuHeight,
              child: Material(
                // The ground of every menu; the cursor stands out from it.
                color: DsColors.of(context).overlay,
                shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(
                    DsShape.of(context).radiusControl,
                  ),
                  side: DsShape.of(context).overlaySide(scheme),
                ),
                clipBehavior: Clip.antiAlias,
                child: _withHint(
                  context,
                  ListView.builder(
                    controller: _scroll,
                    padding: const EdgeInsets.symmetric(vertical: DsSpace.xs),
                    itemExtent: DsDropdownField.itemHeight,
                    itemCount: _items.length,
                    itemBuilder: (context, i) {
                      final item = _items[i];
                      final current = i == _cursor;
                      final chosen = i == _selected;
                      // `option:<value>`: a script picks the variant by its
                      // value, not by its label; a screen reader does not read
                      // an identifier.
                      return Semantics(
                        identifier: optionIdOf(item.value),
                        button: true,
                        selected: chosen,
                        enabled: item.enabled,
                        child: MouseRegion(
                          cursor: item.enabled
                              ? SystemMouseCursors.click
                              : SystemMouseCursors.basic,
                          // A move of the mouse, not a variant that came
                          // under a resting pointer: the list scrolled by
                          // ↑ ↓ keeps the cursor of the keys.
                          onHover: item.enabled
                              ? (_) {
                                  if (_cursor != i) setState(() => _cursor = i);
                                }
                              : null,
                          child: GestureDetector(
                            behavior: HitTestBehavior.opaque,
                            // A choice with the mouse leaves the keyboard in
                            // the field, even when the click moved the DOM
                            // focus away (the web with semantics).
                            onTap: item.enabled
                                ? () {
                                    _pick(i);
                                    _close();
                                    if (!_focus.hasFocus) _focus.requestFocus();
                                  }
                                : _hintOf(i) == null
                                ? null
                                // A finger tap shows why the variant cannot be
                                // chosen (the mouse reads the tooltip by
                                // hovering).
                                : () {
                                    if (InputModeScope.of(context) ==
                                        InputMode.touch) {
                                      setState(() => _told = i);
                                    }
                                  },
                            // The cursor has the shared selection colour of the
                            // lists (`GridStyle.selectionColor`): the pale
                            // «secondaryContainer» of «Сучасна» is the colour
                            // of the list itself, so with it ↑ ↓ would be
                            // invisible.
                            child: _explainedByFinger(
                              i,
                              Container(
                                color: current
                                    ? cursorColor
                                    : chosen
                                    ? scheme.surfaceContainerHighest
                                    : null,
                                padding: const EdgeInsets.symmetric(
                                  horizontal: DsSpace.md,
                                ),
                                alignment: Alignment.centerLeft,
                                child: DefaultTextStyle(
                                  style: item.enabled
                                      ? style.copyWith(
                                          color: current
                                              ? scheme.onPrimaryContainer
                                              : null,
                                          fontWeight: chosen
                                              ? DsFontWeight.strong
                                              : null,
                                        )
                                      : style.copyWith(
                                          color: theme.disabledColor,
                                        ),
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  softWrap: false,
                                  child: switch (_hintOf(i)) {
                                    // A hover only: the list is a follower
                                    // of the field, where a tooltip cannot
                                    // place itself for a long press.
                                    final h? => Tooltip(
                                      message: h,
                                      triggerMode: TooltipTriggerMode.manual,
                                      child: item.child,
                                    ),
                                    null => item.child,
                                  },
                                ),
                              ),
                            ),
                          ),
                        ),
                      );
                    },
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
