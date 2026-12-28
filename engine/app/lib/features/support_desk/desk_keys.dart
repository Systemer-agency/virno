import 'dart:ui';

/// Keeps from the program the keys pressed in the panel's own bar.
///
/// The web engine takes every key of the page on `window`, before anything on
/// the page, and the framework gives it to the widget it focuses. A dialog keeps
/// that focus on itself whatever the browser focuses, so Esc in the bar would
/// close the dialog under the panel, and Enter would save it. An early handler
/// of the focus manager is no way out: a key it stops counts as handled, and
/// the browser then does nothing with it either. Here the framework never hears
/// of the key, and the browser does what the key does.
class DeskKeys {
  /// The physical keys whose press the program has not heard of: it does not
  /// hear of their repeats and their release either, wherever the keyboard is by
  /// then (Enter on «Закрити підтримку» is released over the program).
  final _kept = <int>{};

  /// Filters the keys of [dispatcher] while [inPanel] says the keyboard is
  /// there.
  void install(PlatformDispatcher dispatcher, bool Function() inPanel) {
    final handler = dispatcher.onKeyData;
    dispatcher.onKeyData = (data) {
      if (!keeps(data, inPanel: inPanel())) return handler?.call(data) ?? false;
      handler?.call(_nothing);
      return false;
    };
  }

  /// What the engine itself sends for a key it leaves out. Something has to
  /// come: if the first key of the session were only dropped, the framework
  /// would take the engine for an old one and read every key from its raw
  /// message, past this filter.
  static const _nothing = KeyData(
    timeStamp: Duration.zero,
    type: KeyEventType.down,
    physical: 0,
    logical: 0,
    character: null,
    synthesized: false,
  );

  /// Whether [data] stays unknown to the program.
  bool keeps(KeyData data, {required bool inPanel}) {
    switch (data.type) {
      case KeyEventType.down:
        inPanel ? _kept.add(data.physical) : _kept.remove(data.physical);
        return inPanel;
      case KeyEventType.repeat:
        return inPanel || _kept.contains(data.physical);
      case KeyEventType.up:
        // The release of a key pressed in the program (Ctrl+Shift+B that opened
        // the panel) reaches it, or the key would stay down for it.
        return _kept.remove(data.physical);
    }
  }
}
