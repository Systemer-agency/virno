import 'package:material_ui/material_ui.dart';

import '../../dialogs/arrow_focus/arrow_focus.dart';

/// The entries of a `PopupMenuButton` that the keyboard can walk however the
/// menu was opened («Стрілки»): ↓ / ↑ move through the entries, Enter runs one,
/// Esc closes the menu.
///
/// A `PopupMenuButton` opened by a click gives the focus to the menu, not to an
/// entry. In the desktop client the app's arrow keys then move to the first
/// entry; on the web they scroll, the menu has nothing to scroll, and ↓ / Enter
/// would do nothing (the user menu). So an invisible node takes the focus when
/// the menu opens, and the arrows go through [ArrowFocus]: the first ↓ moves to
/// the first entry, as in the desktop client.
///
/// A choice menu (the organization in the top bar) opens on the current value:
/// [initialValue] marks its entry as current (the highlight of a selected
/// `PopupMenuButton` entry) and puts the keyboard on it, so ↓ / ↑ continue from
/// there. The button itself gets no `initialValue`: the whole menu is a single
/// entry of the button, so the button would highlight all of it.
///
/// ```dart
/// PopupMenuButton<String>(
///   itemBuilder: (_) => [ArrowMenu(entries: [...])],
/// )
/// ```
class ArrowMenu<T> extends PopupMenuEntry<T> {
  const ArrowMenu({super.key, required this.entries, this.initialValue});

  /// The entries, in order: items, dividers.
  final List<PopupMenuEntry<T>> entries;

  /// The value of the current entry, which is highlighted and has the keyboard.
  final T? initialValue;

  /// The key of the current entry ([initialValue]).
  static const currentKey = Key('arrow-menu-current');

  @override
  double get height => entries.fold(0.0, (h, e) => h + e.height);

  @override
  bool represents(T? value) => entries.any((e) => e.represents(value));

  @override
  State<ArrowMenu<T>> createState() => _ArrowMenuState<T>();
}

class _ArrowMenuState<T> extends State<ArrowMenu<T>> {
  /// Where the keyboard is before the first arrow key. Once it has moved to an
  /// entry, this node no longer takes the focus: ↑ on the first entry stays
  /// there (the arrows ignore `skipTraversal`).
  final _start = FocusNode(debugLabel: 'arrow-menu-start', skipTraversal: true);

  /// Wraps the current entry; the focus goes to the entry inside it.
  final _current = FocusNode(
    debugLabel: 'arrow-menu-current',
    skipTraversal: true,
    canRequestFocus: false,
  );

  /// The index of the [ArrowMenu.initialValue] entry, or -1.
  int get _currentIndex {
    final value = widget.initialValue;
    if (value == null) return -1;
    return widget.entries.indexWhere((e) => e.represents(value));
  }

  @override
  void initState() {
    super.initState();
    _start.addListener(_leftStart);
    if (_currentIndex >= 0) {
      _start.canRequestFocus = false;
      WidgetsBinding.instance.addPostFrameCallback((_) => _focusCurrent());
    }
  }

  /// Moves the keyboard to the current entry (its first node that takes the
  /// focus: the ink of the item).
  void _focusCurrent() {
    if (!mounted) return;
    for (final node in _current.descendants) {
      if (node.canRequestFocus && !node.skipTraversal) {
        node.requestFocus();
        return;
      }
    }
    // The current entry takes no focus (disabled): start from the top, as in a
    // menu with no current value.
    _start.canRequestFocus = true;
    _start.requestFocus();
  }

  void _leftStart() {
    if (!_start.hasFocus && _start.canRequestFocus) {
      _start.canRequestFocus = false;
    }
  }

  @override
  void dispose() {
    _start.dispose();
    _current.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final current = _currentIndex;
    return ArrowFocus(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Focus(
            focusNode: _start,
            autofocus: current < 0,
            child: const SizedBox(height: 0),
          ),
          for (final (i, entry) in widget.entries.indexed)
            if (i == current)
              Focus(
                key: ArrowMenu.currentKey,
                focusNode: _current,
                child: ColoredBox(
                  color: Theme.of(context).highlightColor,
                  child: entry,
                ),
              )
            else
              entry,
        ],
      ),
    );
  }
}
