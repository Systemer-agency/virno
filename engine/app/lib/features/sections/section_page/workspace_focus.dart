import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// Keyboard handling for a block of a section's workplace: the block is one Tab
/// stop (the entry focused last in it), and the arrows move between its entries
/// laid out in [columns] columns (a grid of cards or tiles, the rows of the
/// index). Past the first or last row, an arrow moves on to the block above or
/// below ([onLeave]), following the eye down the page.
class RovingFocus {
  RovingFocus(this.label);

  /// A name for the debugger.
  final String label;

  final _nodes = <FocusNode>[];

  /// The entry Tab stops at.
  int _current = 0;

  /// The focus node of entry [i] (created on first request).
  FocusNode node(int i) {
    while (_nodes.length <= i) {
      final index = _nodes.length;
      final node = FocusNode(debugLabel: '$label/$index')
        ..skipTraversal = index != _current;
      node.addListener(() {
        // Runs after the focus manager has notified every node, because
        // changing `skipTraversal` marks nodes dirty while it is iterating over
        // them.
        if (node.hasFocus) scheduleMicrotask(() => _rove(index));
      });
      _nodes.add(node);
    }
    return _nodes[i];
  }

  void _rove(int index) {
    if (index == _current || index >= _nodes.length) return;
    _current = index;
    for (final (i, n) in _nodes.indexed) {
      n.skipTraversal = i != _current;
    }
  }

  /// The entry that has keyboard focus; `null` if none does.
  int? get focusedIndex {
    final i = _nodes.indexWhere((n) => n.hasFocus);
    return i < 0 ? null : i;
  }

  /// Drops entries beyond [count] (fewer actions, fewer tiles): if the one
  /// where Tab stopped is gone, Tab stops at the first one again.
  void keep(int count) {
    if (_current >= count && count > 0) _rove(0);
  }

  /// Moves keyboard focus to the entry where Tab stops; `false` if there is
  /// none.
  bool focus({bool last = false}) {
    if (_nodes.isEmpty) return false;
    final i = last ? _nodes.length - 1 : _current.clamp(0, _nodes.length - 1);
    if (_nodes[i].context == null) return false;
    _nodes[i].requestFocus();
    return true;
  }

  /// Handles the arrows over [count] entries in [columns] columns; [onLeave] is
  /// called for an arrow past the edge (`up: true` means above the first row).
  KeyEventResult onKey(
    KeyEvent event, {
    required int count,
    required int columns,
    void Function({required bool up})? onLeave,
  }) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isControlPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed ||
        keyboard.isShiftPressed) {
      return KeyEventResult.ignored;
    }
    final at = _nodes.indexWhere((n) => n.hasFocus);
    if (at < 0 || at >= count) return KeyEventResult.ignored;
    final int? to = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowLeft => at > 0 ? at - 1 : null,
      LogicalKeyboardKey.arrowRight => at + 1 < count ? at + 1 : null,
      LogicalKeyboardKey.arrowUp => at - columns,
      LogicalKeyboardKey.arrowDown => at + columns,
      LogicalKeyboardKey.home => 0,
      LogicalKeyboardKey.end => count - 1,
      _ => null,
    };
    if (to == null) {
      final arrow =
          event.logicalKey == LogicalKeyboardKey.arrowLeft ||
          event.logicalKey == LogicalKeyboardKey.arrowRight;
      return arrow ? KeyEventResult.handled : KeyEventResult.ignored;
    }
    if (to < 0 || to >= count) {
      // A row below the last one that is not full: its last entry.
      if (to >= count && at ~/ columns < (count - 1) ~/ columns) {
        node(count - 1).requestFocus();
        return KeyEventResult.handled;
      }
      onLeave?.call(up: to < 0);
      return KeyEventResult.handled;
    }
    node(to).requestFocus();
    return KeyEventResult.handled;
  }

  void dispose() {
    for (final n in _nodes) {
      n.dispose();
    }
    _nodes.clear();
  }
}
