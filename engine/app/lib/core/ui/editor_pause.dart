// A page's editor steps aside while another part of the window, such as a
// module's panel (`ShellDockArea`), holds the keyboard for a while, and then
// comes back as it was. One seam serves every editor: the window asks it once,
// before the keyboard leaves ([EditorPause.pause]), and then either brings the
// keyboard back ([PausedEditor.comeBack]: Esc in the panel, the panel closed)
// or tells the editor the user went elsewhere ([PausedEditor.giveUp]: a click
// on another field).
import 'dart:async';

import 'package:flutter/widgets.dart';

/// An editor that stepped aside.
final class PausedEditor {
  const PausedEditor({required this.comeBack, this.giveUp});

  /// The keyboard back to the editor in the state it had: the focus, the
  /// text with its caret and selection, an edit or a search it was in.
  final VoidCallback comeBack;

  /// The user went elsewhere: the editor now does what losing focus does
  /// (commits, shows its value again).
  final VoidCallback? giveUp;
}

/// What an editor does when the keyboard leaves it for a while.
typedef EditorStepAside = PausedEditor Function();

/// The page editors and how they step aside.
///
/// * An editor that changes when it loses focus registers on its focus node:
///   every metadata editor that holds text (`FieldEditor`: a text, a number, a
///   date, a period, a list of codes, a reference with its search;
///   [PausableEditor]) and a table part's grid (a cell being typed, a search in
///   a reference cell; `table_section_grid.dart`). While the keyboard is away,
///   losing focus does nothing (no commit, no new display, an open list stays).
///   The editor comes back exactly as it was or, once the user goes elsewhere,
///   does what losing focus does.
/// * Any other focusable element (a checkbox, a list choice, a button, a
///   standalone text field): its node (or, if that is gone, its nearest
///   ancestor still in the tree) and its text field's caret come back.
///
/// The panel's keyboard matrix pins the kinds of editors
/// (test/shell/app_shell/shell_dock_area/dock_keyboard_matrix_test.dart): every
/// `*_editor.dart` of `FieldEditor` has a row there.
abstract final class EditorPause {
  static final _editors = <FocusNode, EditorStepAside>{};

  /// Whether the node's editor holds typed text that is not its value yet
  /// ([PausableEditor.holdsTyping]).
  static final _typing = <FocusNode, bool Function()>{};

  /// Whether [focus] is in a metadata editor ([PausableEditor]) with nothing
  /// typed into it, so its text is its value: there is no user text to undo and
  /// no search being typed. `false` for any other text field (the user may have
  /// typed into it).
  static bool untypedAt(FocusNode focus) {
    for (final node in [focus, ...focus.ancestors]) {
      final typing = _typing[node];
      if (typing != null) return !typing();
    }
    return false;
  }

  /// Whether a metadata editor at or under [node] holds typed text that is not
  /// its value yet: a value being typed, or a reference search with its list
  /// (also while the keyboard is in a panel).
  static bool typingUnder(FocusNode node) => _typing.entries.any(
    (e) =>
        (identical(e.key, node) || e.key.ancestors.contains(node)) && e.value(),
  );

  /// [node] (or a node under it) holds the keyboard of [stepAside]'s editor.
  static void register(FocusNode node, EditorStepAside stepAside) =>
      _editors[node] = stepAside;

  /// Removes [stepAside] if it is still the one registered for [node].
  static void unregister(FocusNode node, EditorStepAside stepAside) {
    if (identical(_editors[node], stepAside)) _editors.remove(node);
  }

  /// Called as the keyboard leaves [focus]: the nearest registered editor (the
  /// node itself or an ancestor) steps aside on its own terms; anything else
  /// keeps its node and caret.
  static PausedEditor pause(FocusNode focus) {
    for (final node in [focus, ...focus.ancestors]) {
      final own = _editors[node];
      if (own != null) return own();
    }
    return _plain(focus);
  }

  static PausedEditor _plain(FocusNode focus) {
    final chain = [focus, ...focus.ancestors];
    final kept = editableOf(focus)?.textEditingValue;
    return PausedEditor(
      comeBack: () {
        for (final node in chain) {
          if (node.context == null || !node.canRequestFocus) continue;
          if (node is FocusScopeNode) break;
          node.requestFocus();
          if (identical(node, focus)) {
            scheduleMicrotask(() => restoreCaret(node, kept));
          }
          return;
        }
      },
    );
  }

  /// The text field whose focus node is [node].
  static EditableTextState? editableOf(FocusNode? node) =>
      node?.context?.findAncestorStateOfType<EditableTextState>();

  /// Restores the caret and selection [kept] of [node]'s text field if the text
  /// is unchanged; otherwise puts the caret at the end, never selecting all
  /// (the next key would replace it). Call it after the field has taken focus,
  /// because a field on desktop and web selects all its text then.
  static void restoreCaret(FocusNode node, TextEditingValue? kept) {
    // A node with focus is in the tree, so its element can be queried (a field
    // gone in the meantime, with its page or dialog, is not).
    if (!node.hasFocus) return;
    final edit = editableOf(node);
    if (edit == null || !edit.mounted) return;
    final now = edit.textEditingValue;
    final same =
        kept != null &&
        kept.text == now.text &&
        kept.selection.isValid &&
        kept.selection.end <= now.text.length;
    edit.widget.controller.selection = same
        ? kept.selection
        : TextSelection.collapsed(offset: now.text.length);
  }

  /// Whether [node] is a text field that hides what is typed (a password, a
  /// token): the keyboard does not leave it for a panel.
  static bool hidesInput(FocusNode? node) =>
      editableOf(node)?.widget.obscureText ?? false;
}

/// A metadata editor that, on losing focus, commits the typed text or shows its
/// value again. While the keyboard is in a panel ([paused]) its focus listener
/// does nothing. [onLeave] is what that listener does when focus is really
/// lost.
mixin PausableEditor<T extends StatefulWidget> on State<T> {
  /// The keyboard has gone to a panel for a while, so losing focus now does not
  /// mean leaving.
  bool paused = false;

  FocusNode? _watched;
  late final EditorStepAside _stepAside = _pause;

  /// The editor holds the keyboard through [node].
  void watchPause(FocusNode node) {
    if (identical(_watched, node)) return;
    unwatchPause();
    _watched = node;
    EditorPause.register(node, _stepAside);
    EditorPause._typing[node] = _holdsTypingNow;
  }

  void unwatchPause() {
    final node = _watched;
    if (node != null) {
      EditorPause.unregister(node, _stepAside);
      // A tear-off of the same editor is equal, not identical.
      if (EditorPause._typing[node] == _holdsTypingNow) {
        EditorPause._typing.remove(node);
      }
    }
    _watched = null;
  }

  /// Whether the field holds typed text that is not its value yet, such as an
  /// uncommitted value or a reference search (read by `EditorPause.untypedAt`
  /// and `EditorPause.typingUnder`: Ctrl+Z of a module's change, a change of a
  /// field being typed). Defaults to never, for an editor whose every key is
  /// its value.
  bool get holdsTyping => false;

  bool _holdsTypingNow() => mounted && holdsTyping;

  /// What the loss of the focus does to this editor.
  void onLeave();

  /// What the editor keeps besides its text and caret (for a reference field,
  /// whether its list was open). [_pause] calls it before the keyboard leaves.
  /// The default keeps nothing.
  VoidCallback? keepWhilePaused() => null;

  PausedEditor _pause() {
    final node = _watched!;
    final kept = EditorPause.editableOf(node)?.textEditingValue;
    paused = node.hasFocus;
    final more = keepWhilePaused();
    return PausedEditor(
      comeBack: () {
        paused = false;
        if (!mounted) return;
        node.requestFocus();
        scheduleMicrotask(() {
          EditorPause.restoreCaret(node, kept);
          more?.call();
        });
      },
      giveUp: () {
        if (!paused) return;
        paused = false;
        if (mounted && !node.hasFocus) onLeave();
      },
    );
  }
}
