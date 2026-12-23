import 'package:flutter/gestures.dart' show kDoubleTapTimeout, kTouchSlop;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// Keyboard and mouse handling for a date field's calendar
/// (`showAppDatePicker`, F4), wrapped around the Material `DatePickerDialog`
/// [child]:
///
/// * it opens with focus on its day. The Material picker focuses nothing, so
///   the arrows and Enter would be lost and Tab would go to the month selector
///   first (as with the date of a receipt in an advance report). The arrows
///   move the day (the picker's own keys);
/// * Enter on a day takes it and confirms with one key, as typing the date and
///   Enter does;
/// * a double click (double tap) on a day takes it and confirms, as in the
///   calendar of BAS and every desktop program: a single click only chooses the
///   day and would still need «OK».
class DatePickerKeys extends StatefulWidget {
  const DatePickerKeys({super.key, required this.child});

  final Widget child;

  @override
  State<DatePickerKeys> createState() => _DatePickerKeysState();
}

class _DatePickerKeysState extends State<DatePickerKeys> {
  final _scope = FocusNode(debugLabel: 'calendar', skipTraversal: true);

  /// The last press of a pointer on the grid of days: when and where.
  Duration? _lastDown;
  Offset? _lastAt;

  /// The press under way is the second of a double click on a day.
  bool _double = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _focusDays());
  }

  @override
  void dispose() {
    _scope.dispose();
    super.dispose();
  }

  /// Whether this is the day grid: its children are the days of the month
  /// (28–31 nodes that Tab skips; the picker's arrow keys focus one of them).
  static bool _isDayGrid(FocusNode node) {
    final days = node.children;
    return days.length >= 28 &&
        days.length <= 31 &&
        days.every((d) => d.skipTraversal);
  }

  FocusNode? _dayGrid() {
    for (final node in _scope.descendants) {
      if (_isDayGrid(node)) return node;
    }
    return null;
  }

  /// Focuses the day grid unless something else in the picker has focus (its
  /// text field in input mode); the picker then focuses the chosen day.
  void _focusDays() {
    if (!mounted) return;
    final focused = FocusManager.instance.primaryFocus;
    if (focused != null &&
        focused != _scope &&
        _scope.descendants.contains(focused)) {
      return;
    }
    _dayGrid()?.requestFocus();
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final key = event.logicalKey;
    if (key != LogicalKeyboardKey.enter &&
        key != LogicalKeyboardKey.numpadEnter) {
      return KeyEventResult.ignored;
    }
    final hw = HardwareKeyboard.instance;
    if (hw.isControlPressed ||
        hw.isAltPressed ||
        hw.isMetaPressed ||
        hw.isShiftPressed) {
      return KeyEventResult.ignored;
    }
    final day = FocusManager.instance.primaryFocus;
    final grid = day?.parent;
    final context = day?.context;
    if (day == null || grid == null || context == null || !_isDayGrid(grid)) {
      return KeyEventResult.ignored;
    }
    // The day is chosen as by a click, then confirmed.
    Actions.maybeInvoke(context, const ActivateIntent());
    WidgetsBinding.instance.addPostFrameCallback((_) => _confirm());
    return KeyEventResult.handled;
  }

  /// Whether [position] (global) is on the day grid of the shown month: a
  /// double click elsewhere (the year list, the month arrows, the buttons)
  /// confirms nothing.
  bool _onDays(Offset position) {
    final box = _dayGrid()?.context?.findRenderObject();
    if (box is! RenderBox || !box.hasSize) return false;
    final local = box.globalToLocal(position);
    return (Offset.zero & box.size).contains(local);
  }

  void _onDown(PointerDownEvent event) {
    final last = _lastDown;
    final at = _lastAt;
    _double =
        last != null &&
        at != null &&
        event.timeStamp - last <= kDoubleTapTimeout &&
        (event.position - at).distance <= kTouchSlop &&
        _onDays(event.position);
    // A third press starts a new pair.
    _lastDown = _double ? null : event.timeStamp;
    _lastAt = _double ? null : event.position;
  }

  /// On the second release of a double click, the day under it is chosen by its
  /// own tap (the gesture is decided after this listener), and the picker
  /// confirms it in the next frame.
  void _onUp(PointerUpEvent event) {
    if (!_double) return;
    _double = false;
    if (!_onDays(event.position)) return;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => _confirm())
      ..scheduleFrame();
  }

  /// Presses the confirmation of the picker: the last text button of its
  /// actions («Скасувати», «OK»).
  void _confirm() {
    if (!mounted) return;
    VoidCallback? confirm;
    void visit(Element e) {
      final w = e.widget;
      if (w is TextButton && w.onPressed != null) confirm = w.onPressed;
      e.visitChildren(visit);
    }

    (context as Element).visitChildren(visit);
    confirm?.call();
  }

  @override
  Widget build(BuildContext context) => Listener(
    onPointerDown: _onDown,
    onPointerUp: _onUp,
    child: Focus(focusNode: _scope, onKeyEvent: _onKey, child: widget.child),
  );
}
