import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// Keeps a hint from consuming the Esc of a dialog, a menu or a list. On Esc,
/// `WidgetsApp` hides every shown hint ([Tooltip]) and consumes the key before
/// the app's shortcuts (Esc → [DismissIntent]) see it. A hint appears under a
/// mouse that merely rests where a list opens, so without this widget a list of
/// the preset periods opened with Alt+↓ under a resting mouse, or any dialog
/// with a hint under the mouse, would need Esc twice.
///
/// When a hint is shown and the app's Esc → [DismissIntent] finds an action
/// under the focus that takes the key ([escapeTakenUnder]: a dialog, a menu, a
/// list over a field), this widget hides the hints and gives the key to that
/// action immediately: one Esc closes the window, and the hint goes with it.
/// Otherwise the key passes on: with nothing else to close, Esc just hides the
/// hint; a page that handles Esc itself (`PageBackKeys`) is under the focus and
/// gets it first.
///
/// It sits at the root of the app, in the `builder` of `MaterialApp`
/// (`OblikApp`), below the default shortcuts and the hint Esc handling of
/// `WidgetsApp`.
class TooltipEscape extends StatelessWidget {
  const TooltipEscape({super.key, required this.child});

  final Widget child;

  static const _key = SingleActivator(LogicalKeyboardKey.escape);

  KeyEventResult _onKey(KeyEvent event) {
    if (event is! KeyDownEvent ||
        !_key.accepts(event, HardwareKeyboard.instance)) {
      return KeyEventResult.ignored;
    }
    final focused = FocusManager.instance.primaryFocus?.context;
    if (focused == null || !escapeTakenUnder(focused)) {
      return KeyEventResult.ignored;
    }
    if (!Tooltip.dismissAllToolTips()) return KeyEventResult.ignored;
    Actions.invoke(focused, const DismissIntent());
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    includeSemantics: false,
    onKeyEvent: (_, event) => _onKey(event),
    child: child,
  );
}

/// Whether the Esc → [DismissIntent] of the app's shortcuts finds an action
/// under [focused] that takes the key, not counting the root's
/// `DoNothingAction(consumesKey: false)`. It does the same lookup as the
/// shortcuts: the nearest [Actions] that maps the intent.
bool escapeTakenUnder(BuildContext focused) {
  const intent = DismissIntent();
  final action = Actions.maybeFind<Intent>(focused, intent: intent);
  return action != null &&
      action.isEnabled(intent) &&
      action.consumesKey(intent);
}
