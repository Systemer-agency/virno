import 'dart:ui';

import 'package:flutter/foundation.dart';

/// Drops stale «focus this node» actions of the web engine.
///
/// With the semantics tree on (a screen reader, `?semantics=1` of the driver)
/// the web engine tells the framework about every DOM `focus` of a text field's
/// `input` with `SemanticsAction.focus` for the node, including a `focus` the
/// engine makes itself because the framework focuses that field. A `focus` made
/// while the engine renders a frame (the semantics update moves the DOM focus
/// to the field the framework has just focused) is reported from a zero timer
/// (`EnginePlatformDispatcher.invokeOnSemanticsAction`, Flutter 3.47.7). Chrome
/// runs such timers after keys and frames, and while an accountant types (heavy
/// frames of a form in the semantics mode) they can wait 0.5–1.3 s. By then the
/// focus has moved on: Enter, two fields, a few digits. The late actions then
/// arrive in a row, each text field asks for the focus again (`TextField`
/// answers `SemanticsAction.focus` with `requestFocus`), and the focus runs
/// through the fields already left back to the current one. The current field
/// gets the focus anew, the web then selects its whole text, and the next digit
/// replaces what was typed: ЄДРПОУ «3455432» turns into «5» in the setup wizard
/// (a `setTimeout(0)` waited 1 102 ms in the probe log). Likewise, such a late
/// action of a list field (`DsDropdownField`) to which `SemanticsFocusKeeper`
/// gave the DOM focus back takes the focus from the next field after Enter, so
/// «Відсоток оплати» of a sick leave does not let Enter go on.
///
/// Such an action asks for nothing: when the browser focused the element, the
/// framework had already focused the node, or `SemanticsFocusKeeper` only gave
/// the DOM focus back. The keeper calls [noteRedundant] right at that DOM
/// `focus`, before the engine sees it, to count the action to come, and
/// [install] drops it when it arrives, late or not. A `focus` the user makes (a
/// click into another field, a screen reader) is not noted and reaches the
/// framework as before. Without the semantics tree and on the desktop nothing
/// is noted.
abstract final class FocusActionGuard {
  /// Node ids whose upcoming `SemanticsAction.focus` is redundant, with the
  /// number of such actions still expected.
  static final _redundant = <int, int>{};

  /// The filter in front of the binding's handler ([install]).
  static SemanticsActionEventCallback? _filter;

  /// Filters the semantics actions of [dispatcher] by putting itself in front
  /// of the handler the binding has set. Does so again only if the handler has
  /// been set anew since.
  static void install(PlatformDispatcher dispatcher) {
    final handler = dispatcher.onSemanticsActionEvent;
    if (handler != null && identical(handler, _filter)) return;
    void filter(SemanticsActionEvent event) {
      if (_drops(event)) return;
      handler?.call(event);
    }

    _filter = filter;
    dispatcher.onSemanticsActionEvent = filter;
  }

  /// Notes that the browser has just focused the element of node [nodeId] while
  /// the framework already focuses it, or that `SemanticsFocusKeeper` gave it
  /// the focus back: the engine's `SemanticsAction.focus` for this focus asks
  /// for nothing and is dropped when it arrives.
  static void noteRedundant(int nodeId) =>
      _redundant.update(nodeId, (n) => n + 1, ifAbsent: () => 1);

  static bool _drops(SemanticsActionEvent event) {
    if (event.type != SemanticsAction.focus) return false;
    final left = _redundant[event.nodeId];
    if (left == null) return false;
    if (left <= 1) {
      _redundant.remove(event.nodeId);
    } else {
      _redundant[event.nodeId] = left - 1;
    }
    return true;
  }

  /// Forgets the noted actions (a test starts afresh).
  @visibleForTesting
  static void reset() => _redundant.clear();
}
