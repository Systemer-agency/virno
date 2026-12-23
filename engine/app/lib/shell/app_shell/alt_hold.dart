import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// Whether Alt alone is held right now, which shows the key tips of the side
/// menu: small digits beside the entries, like Office KeyTips and Windows
/// access keys. By default the menu shows no keys; holding Alt shows what to
/// press next.
///
/// Becomes `true` immediately when Alt (⌥ on a Mac) goes down with no other key
/// held (the digits show at once, without a delay). Any other key pressed while
/// Alt is held (Alt+2 opening a section, Alt+Tab) turns it off until Alt is
/// pressed again. Releasing Alt or the window leaving the foreground (Alt+Tab
/// to another program) turns it off too.
///
/// The keys themselves (Alt+1…9) always work, however long Alt is held.
class AltHold extends ValueNotifier<bool> {
  AltHold() : super(false) {
    HardwareKeyboard.instance.addHandler(_onKey);
    _lifecycle = AppLifecycleListener(onStateChange: _onLifecycle);
  }

  late final AppLifecycleListener _lifecycle;

  /// Another key was pressed while Alt was held: no tips until Alt is released.
  bool _spoiled = false;

  static bool _isAlt(LogicalKeyboardKey key) =>
      key == LogicalKeyboardKey.altLeft ||
      key == LogicalKeyboardKey.altRight ||
      key == LogicalKeyboardKey.alt;

  /// Only the keys of Alt are down.
  static bool _altAlone() {
    final pressed = HardwareKeyboard.instance.logicalKeysPressed;
    return pressed.isNotEmpty && pressed.every(_isAlt);
  }

  bool _onKey(KeyEvent event) {
    if (event is KeyRepeatEvent) return false;
    if (_isAlt(event.logicalKey)) {
      if (event is KeyDownEvent) {
        if (!_spoiled && _altAlone()) {
          value = true;
        } else {
          _spoil();
        }
      } else if (!HardwareKeyboard.instance.isAltPressed) {
        _reset();
      }
    } else if (event is KeyDownEvent) {
      // Alt+2, Alt+Tab, Ctrl+Alt (AltGr): not a held Alt. A key without
      // Alt only hides what may be left (a missed key up of Alt).
      if (HardwareKeyboard.instance.isAltPressed) {
        _spoil();
      } else {
        _reset();
      }
    }
    // Only observes: the key is passed on to the shortcuts.
    return false;
  }

  void _spoil() {
    _spoiled = true;
    value = false;
  }

  void _reset() {
    _spoiled = false;
    value = false;
  }

  void _onLifecycle(AppLifecycleState state) {
    // Alt+Tab took the window away: the key-up never arrives here.
    if (state != AppLifecycleState.resumed) _reset();
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_onKey);
    _lifecycle.dispose();
    super.dispose();
  }
}
