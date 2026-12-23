/// The arrow keys in a dialog or a card («Стрілки»): between its entries
/// (buttons, a menu, a list, the months, the parts of an explanation) they move
/// the focus; in a focused text they move the caret.
///
/// This is the client's single rule, kept only here:
///
/// * in a text field ← → move the caret by a character, ↑ ↓ in a multi-line
///   field («Опис», «Коментар», «Призначення платежу») move between its lines,
///   and Shift with an arrow selects, as in any program;
/// * a part that moves the focus with the arrows does so only while the focus
///   is outside a text ([focusInText]);
/// * a list that a single-line field filters (the search of a picker, the
///   suggestions of a reference field) may take ↑ ↓ of that field for its
///   cursor; ← → still move the caret there.
///
/// A `Shortcuts` over a text field that maps the arrows to the focus is nearer
/// to the focus than the app's text keys (`DefaultTextEditingShortcuts` of
/// `WidgetsApp`) and wins: the text field answers `DirectionalFocusIntent`
/// itself and does nothing, so the arrows would be lost in every field of every
/// dialog («Що сталося» and «Опис» of «Повідомити про проблему»), while Home
/// and End, which no dialog maps, would work. So [ArrowFocus] steps aside for a
/// text: it does not handle the key, which then reaches the app's text keys.
library;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// Whether the primary focus is in a text: a single-line or multi-line text
/// field, editable or not (a `SelectableText`, whose arrows move the
/// selection). Such a focus keeps the arrows; a part that walks its entries
/// with them leaves them alone ([ArrowFocus]).
bool focusInText() {
  final focused = FocusManager.instance.primaryFocus?.context;
  if (focused == null) return false;
  return focused.widget is EditableText ||
      focused.findAncestorWidgetOfExactType<EditableText>() != null;
}

/// How [ArrowFocus] moves the focus.
enum ArrowFocusOrder {
  /// To the entry in the direction of the arrow (the buttons and entries of
  /// a dialog, the months of a year).
  direction,

  /// → and ↓ go to the next entry, ← and ↑ to the previous one, in reading
  /// order (the values of a formula are on a wrapped line, so «next» is not a
  /// direction).
  reading,
}

/// The arrows move the focus between the entries under [child], except in a
/// text field (the library comment above). On the web their default is to
/// scroll the page; here they do not.
class ArrowFocus extends StatelessWidget {
  const ArrowFocus({
    super.key,
    this.order = ArrowFocusOrder.direction,
    required this.child,
  });

  final ArrowFocusOrder order;
  final Widget child;

  static const _direction = <ShortcutActivator, Intent>{
    SingleActivator(LogicalKeyboardKey.arrowUp): _ArrowIntent.up,
    SingleActivator(LogicalKeyboardKey.arrowDown): _ArrowIntent.down,
    SingleActivator(LogicalKeyboardKey.arrowLeft): _ArrowIntent.left,
    SingleActivator(LogicalKeyboardKey.arrowRight): _ArrowIntent.right,
  };

  static const _reading = <ShortcutActivator, Intent>{
    SingleActivator(LogicalKeyboardKey.arrowRight): _ArrowIntent.next,
    SingleActivator(LogicalKeyboardKey.arrowDown): _ArrowIntent.next,
    SingleActivator(LogicalKeyboardKey.arrowLeft): _ArrowIntent.previous,
    SingleActivator(LogicalKeyboardKey.arrowUp): _ArrowIntent.previous,
  };

  @override
  Widget build(BuildContext context) => Shortcuts(
    debugLabel: 'ArrowFocus',
    shortcuts: switch (order) {
      ArrowFocusOrder.direction => _direction,
      ArrowFocusOrder.reading => _reading,
    },
    child: Actions(actions: {_ArrowIntent: _ArrowAction()}, child: child),
  );
}

/// An arrow key of [ArrowFocus]: a direction, or the next / previous entry. It
/// is a separate intent, not `DirectionalFocusIntent`, because a text field
/// answers that one itself (and swallows the key).
class _ArrowIntent extends Intent {
  const _ArrowIntent._(this.direction, {this.forward});

  static const up = _ArrowIntent._(TraversalDirection.up);
  static const down = _ArrowIntent._(TraversalDirection.down);
  static const left = _ArrowIntent._(TraversalDirection.left);
  static const right = _ArrowIntent._(TraversalDirection.right);
  static const next = _ArrowIntent._(null, forward: true);
  static const previous = _ArrowIntent._(null, forward: false);

  final TraversalDirection? direction;

  /// [next] / [previous]; if `null`, the focus moves by [direction].
  final bool? forward;
}

class _ArrowAction extends Action<_ArrowIntent> {
  /// Disabled in a text: the key is not handled and passes on to the app's text
  /// keys, which move the caret.
  @override
  bool isEnabled(_ArrowIntent intent) => !focusInText();

  /// Invokes the arrow's focus intent from the focused widget, as the app's own
  /// arrows do, so a widget with its own action for it (a menu) keeps it.
  @override
  Object? invoke(_ArrowIntent intent) {
    final context = FocusManager.instance.primaryFocus?.context;
    if (context == null) return null;
    final Intent focus = switch ((intent.direction, intent.forward)) {
      (final TraversalDirection d, _) => DirectionalFocusIntent(d),
      (_, true) => const NextFocusIntent(),
      _ => const PreviousFocusIntent(),
    };
    return Actions.maybeInvoke(context, focus);
  }
}
