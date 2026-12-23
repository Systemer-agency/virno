import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../input_mode/input_mode.dart';
import 'app_action.dart';

/// The standard keys of the program, defined only here. A screen gives an
/// action its key by setting `AppAction.shortcut`; a screen's own key (not in
/// this list) is a `SingleActivator` written directly in the action.
///
/// There is no map «standard command of the server → key»: the same command has
/// different keys in a form and in a list (and the server's `EDIT` is
/// «Записати», not «open»), so the screen provides the key.
abstract final class AppCommands {
  /// Ins: create (lists), a new row (tables). A Mac keyboard has no Ins, so its
  /// counterpart Alt+= (⌥=, the «+» key) does the same on every system
  /// ([CreateActivator]); on a Mac the labels name that combination.
  static const create = CreateActivator();

  /// The name of [create] for a text about the keys: «Натисніть Ins, щоб
  /// створити», on a Mac «Натисніть ⌥=…». A text never writes «Ins» itself
  /// (test/architecture/key_texts_test.dart).
  static String get createKey => hint(create);

  /// Whether [event] is [create] pressed: for a widget that reads the keys
  /// itself (a grid, a list under a field).
  static bool isCreate(KeyEvent event) =>
      create.accepts(event, HardwareKeyboard.instance);

  /// F9 — copy the current row (lists).
  static const copy = SingleActivator(LogicalKeyboardKey.f9);

  /// F9 on a screen without a list of rows: compute without writing (the
  /// preview of a month closing, the schedule of a contract). It works from any
  /// field of the screen, like every function key.
  static const compute = SingleActivator(LogicalKeyboardKey.f9);

  /// F2 — open the current row (lists).
  static const open = SingleActivator(LogicalKeyboardKey.f2);

  /// Del — mark for deletion / clear the mark (lists).
  static const markDeletion = SingleActivator(LogicalKeyboardKey.delete);

  /// Ctrl+S (⌘S on a Mac) — save (forms).
  static const save = PrimaryActivator(LogicalKeyboardKey.keyS);

  /// Ctrl+Enter (⌘↵ on a Mac) — post and close; a catalog item: save and
  /// close.
  static const submit = PrimaryActivator(LogicalKeyboardKey.enter);

  /// Ctrl+Shift+Enter: post (for a type that is not posted, save) and keep the
  /// form open, the «Провести» next to «Провести і закрити». The journal has no
  /// such key (its «Скасувати проведення» is a button only), and a browser uses
  /// it only in its address bar.
  static const submitAndStay = PrimaryActivator(
    LogicalKeyboardKey.enter,
    shift: true,
  );

  /// Ctrl+P (⌘P on a Mac) — print.
  static const print = PrimaryActivator(LogicalKeyboardKey.keyP);

  /// Ctrl+Alt+P: «Зберегти PDF» of the default form, in the web client only;
  /// the companion of Ctrl+P. Ctrl+Shift+P opens Firefox's private window and
  /// never reaches the page, and Ctrl+Shift+S sorts a table. On a Mac it is
  /// ⌥⌘P; a Mac has no AltGr.
  static const savePdf = PrimaryActivator(LogicalKeyboardKey.keyP, alt: true);

  /// Ctrl+Shift+F5 — refresh (F5 reloads the page in a browser).
  static const refresh = SingleActivator(
    LogicalKeyboardKey.f5,
    control: true,
    shift: true,
  );

  /// Shift+F1: «Пояснення розрахунку» of the focused value (a field, a cell, a
  /// row of entries that has an explanation). F1 alone is help.
  static const explain = SingleActivator(LogicalKeyboardKey.f1, shift: true);

  /// Esc: «Назад» from a page opened over another one, outside a text field (a
  /// form closes with it from its fields too). The page's own Esc comes first
  /// (`PageBackKeys`).
  static const back = SingleActivator(LogicalKeyboardKey.escape);

  /// Alt+←: a page's «Назад», as in a browser. It does what «←» of `PageFrame`
  /// does, with the same questions about unsaved changes.
  static const backAlt = SingleActivator(
    LogicalKeyboardKey.arrowLeft,
    alt: true,
  );

  /// Ctrl+C (⌘C on a Mac, where Ctrl+C copies too) — copy the cell under
  /// the cursor or the selected range of a table as TSV
  /// (`core/ui/table_selection/`). A text field keeps its own Ctrl+C.
  static const copyCells = PrimaryActivator(
    LogicalKeyboardKey.keyC,
    alsoControl: true,
  );

  /// Ctrl+Ins — the same as [copyCells], as in BAS and Windows.
  static const copyCellsIns = SingleActivator(
    LogicalKeyboardKey.insert,
    control: true,
  );

  /// Ctrl+Shift+C (⇧⌘C on a Mac): copy a table range with the line of its
  /// column headers first.
  static const copyWithHeaders = PrimaryActivator(
    LogicalKeyboardKey.keyC,
    shift: true,
    alsoControl: true,
  );

  /// Ctrl+A (⌘A on a Mac) — select the whole table (a text field keeps its
  /// own Ctrl+A).
  static const selectAll = PrimaryActivator(
    LogicalKeyboardKey.keyA,
    alsoControl: true,
  );

  /// Ctrl+K (⌘K on a Mac): «Пошук і команди», the shell's palette
  /// (`ShellKeys.palette` binds it).
  static const palette = PrimaryActivator(LogicalKeyboardKey.keyK);

  /// Ctrl+Z (⌘Z on a Mac): undo outside a text field (the report builder, marks
  /// on a screenshot, «Повернути, як було» of a form).
  static const undo = PrimaryActivator(LogicalKeyboardKey.keyZ);

  /// Ctrl+Y: redo; on a Mac ⇧⌘Z, the Mac convention (a screen that supports
  /// redo takes both).
  static SingleActivator get redo => commandKey
      ? const PrimaryActivator(LogicalKeyboardKey.keyZ, shift: true)
      : const SingleActivator(LogicalKeyboardKey.keyY, control: true);

  /// Ctrl+↑ (⌘↑ on a Mac): move the current row up in a table part or an
  /// ordered list of the report builder. Outside a text field only: in a Mac
  /// text field ⌘↑ moves the cursor to the start of the text (a grid leaves it
  /// to the field while a cell is edited). Alt+↑ does the same where a list
  /// accepts it.
  static const moveRowUp = PrimaryActivator(LogicalKeyboardKey.arrowUp);

  /// Ctrl+↓ (⌘↓ on a Mac) — move the current row down ([moveRowUp]).
  static const moveRowDown = PrimaryActivator(LogicalKeyboardKey.arrowDown);

  /// Whether the keys of the program use ⌘ where other systems use Ctrl
  /// (`PrimaryActivator`): on macOS and iOS (an iPad with a keyboard). The
  /// platform is that of the build, and on the web the browser's system, which
  /// `defaultTargetPlatform` reads from the browser there (a Mac with Chrome or
  /// Safari is macOS); the tests set `debugDefaultTargetPlatformOverride`. This
  /// rule lives only here.
  static bool get commandKey => switch (defaultTargetPlatform) {
    TargetPlatform.macOS || TargetPlatform.iOS => true,
    _ => false,
  };

  /// Whether the primary modifier is held now (⌘ on a Mac, Ctrl elsewhere), for
  /// a widget that reads its keys itself (a grid passes Ctrl+S / ⌘S to the form
  /// around it).
  static bool get primaryHeld {
    final keyboard = HardwareKeyboard.instance;
    return commandKey ? keyboard.isMetaPressed : keyboard.isControlPressed;
  }

  /// Whether [event] is [explain] pressed (a key down, the modifiers
  /// exactly Shift): for a widget that reads the keys itself (a grid).
  static bool isExplain(KeyEvent event) =>
      event is KeyDownEvent &&
      explain.accepts(event, HardwareKeyboard.instance);

  /// The function keys F1…F12: no text field types or edits with them, so
  /// the key of an action acts from a field of its host (`ActionHost`).
  static bool isFunctionKey(LogicalKeyboardKey key) =>
      _functionKeys.contains(key);

  static final _functionKeys = {
    LogicalKeyboardKey.f1,
    LogicalKeyboardKey.f2,
    LogicalKeyboardKey.f3,
    LogicalKeyboardKey.f4,
    LogicalKeyboardKey.f5,
    LogicalKeyboardKey.f6,
    LogicalKeyboardKey.f7,
    LogicalKeyboardKey.f8,
    LogicalKeyboardKey.f9,
    LogicalKeyboardKey.f10,
    LogicalKeyboardKey.f11,
    LogicalKeyboardKey.f12,
  };

  /// The keys of [actions] (the actions of one `ActionHost`) that more than one
  /// of them takes: «Ctrl+Enter: closeMonth, closeYear». One host is one place,
  /// where a key means one command; this is the registry of the program's keys
  /// («конфлікти виявляє реєстр AppCommands»). Empty means no conflict. The
  /// same key in a form and in a list is not a conflict: they are different
  /// hosts.
  static List<String> conflicts(Iterable<AppAction> actions) {
    final byKey = <String, List<String>>{};
    for (final a in actions) {
      final key = a.shortcut;
      if (key == null) continue;
      final name = [
        if (key.control) 'Ctrl',
        if (key.alt) 'Alt',
        if (key.shift) 'Shift',
        if (key.meta) 'Meta',
        key.trigger.keyLabel,
      ].join('+');
      byKey.putIfAbsent(name, () => []).add(a.id);
    }
    return [
      for (final MapEntry(:key, :value) in byKey.entries)
        if (value.length > 1) '$key: ${value.join(', ')}',
    ];
  }

  /// The key as a user reads it: «Ins», «F9», «Del», «Ctrl+S», «Ctrl+Enter»,
  /// «Ctrl+Shift+F5». On a Mac ([commandKey]) it is written as Mac menus write
  /// it, with the modifier symbols in the order ⌃ ⌥ ⇧ ⌘ and no «+»: «⌘S», «⌘↵»,
  /// «⇧⌘C», «⌥⌘P», «⌃⇧F5», «⇧F1».
  static String hint(SingleActivator key) {
    if (key is CreateActivator && commandKey) return hint(key.pair);
    if (commandKey) {
      return [
        if (key.control) '⌃',
        if (key.alt) '⌥',
        if (key.shift) '⇧',
        if (key.meta) '⌘',
        _macNames[key.trigger] ?? _keyName(key.trigger),
      ].join();
    }
    return [
      if (key.control) 'Ctrl',
      if (key.alt) 'Alt',
      if (key.shift) 'Shift',
      if (key.meta) 'Meta',
      _keyName(key.trigger),
    ].join('+');
  }

  /// A label (of a button, a menu entry, a tooltip) with its key, as mouse and
  /// keyboard users read it: «Записати (Ctrl+Enter)». In touch mode
  /// (`InputModeScope`) it is just the [label], since touch has no Ctrl+Enter;
  /// without a [key] it is the [label] too. This is the only place a label gets
  /// its key; the widget that asks is rebuilt when the mode changes.
  static String withKey(
    BuildContext context,
    String label,
    SingleActivator? key,
  ) => key == null || InputModeScope.of(context) == InputMode.touch
      ? label
      : '$label (${hint(key)})';

  /// A text about keys (the empty state of a list, «Записів немає. Натисніть
  /// Ins, щоб створити.», or a legend under a table): [keys] for the mouse and
  /// the keyboard; in touch mode [touch], the same said for a finger, or
  /// nothing (`''`). Touch has no Ins, so «Натисніть Ins» would ask for
  /// something a finger cannot do. A label with its key in brackets is
  /// [withKey]. This is the only place such a text is chosen; the widget that
  /// asks is rebuilt when the mode changes. The architecture test
  /// `key_texts_test.dart` requires it (or [withKey]) for the texts of `lib/`
  /// that name a key or a double click.
  static String byInput(
    BuildContext context, {
    required String keys,
    required String touch,
  }) => InputModeScope.of(context) == InputMode.touch ? touch : keys;

  /// The button label of [action]: «Створити (Ins)», or «Створити» in touch
  /// mode ([withKey]).
  static String labelOf(BuildContext context, AppAction action) =>
      withKey(context, action.label, action.shortcut);

  static final _names = <LogicalKeyboardKey, String>{
    LogicalKeyboardKey.insert: 'Ins',
    LogicalKeyboardKey.delete: 'Del',
    LogicalKeyboardKey.escape: 'Esc',
    LogicalKeyboardKey.enter: 'Enter',
    LogicalKeyboardKey.numpadEnter: 'Enter',
    LogicalKeyboardKey.pageUp: 'PgUp',
    LogicalKeyboardKey.pageDown: 'PgDn',
    LogicalKeyboardKey.arrowUp: '↑',
    LogicalKeyboardKey.arrowDown: '↓',
    LogicalKeyboardKey.arrowLeft: '←',
    LogicalKeyboardKey.arrowRight: '→',
    LogicalKeyboardKey.space: 'Пробіл',
  };

  /// The keys that a Mac names differently. Enter is «↵», not the «↩» of Mac
  /// menus, because web fonts draw «↩» as a coloured emoji.
  static final _macNames = <LogicalKeyboardKey, String>{
    LogicalKeyboardKey.enter: '↵',
    LogicalKeyboardKey.numpadEnter: '↵',
  };

  static String _keyName(LogicalKeyboardKey key) =>
      _names[key] ?? key.keyLabel.toUpperCase();
}

/// A chord with the primary modifier: Ctrl+[trigger] on Linux and Windows,
/// ⌘+[trigger] on a Mac (`AppCommands.commandKey`), so «Записати» is ⌘S there,
/// as in every Mac program. This is the only place where a key of the program
/// gets ⌘ instead of Ctrl: a screen writes
/// `PrimaryActivator(LogicalKeyboardKey.keyS)` instead of
/// `SingleActivator(LogicalKeyboardKey.keyS, control: true)`, and the key's
/// label (`AppCommands.hint`) follows.
///
/// [control] and [meta] are read when the key is pressed or shown, so the
/// constant follows the platform (including a test that sets
/// `debugDefaultTargetPlatformOverride`).
///
/// With [alsoControl], Ctrl+[trigger] does the same on a Mac (copying a table:
/// Ctrl+C, Ctrl+A in a grid mean nothing else there), while the label says ⌘.
/// The exception is a key that a Mac text field reads with Ctrl (Ctrl+A goes to
/// the start of the line, Ctrl+P to the line above): such a key acts only
/// outside a text field.
class PrimaryActivator extends SingleActivator {
  const PrimaryActivator(
    super.trigger, {
    super.shift,
    super.alt,
    this.alsoControl = false,
  }) : super(control: true);

  /// On a Mac Ctrl+[trigger] is accepted too.
  final bool alsoControl;

  @override
  bool get control => !AppCommands.commandKey;

  @override
  bool get meta => AppCommands.commandKey;

  @override
  bool accepts(KeyEvent event, HardwareKeyboard state) {
    if (super.accepts(event, state)) return true;
    if (!alsoControl || !AppCommands.commandKey) return false;
    return SingleActivator(
      trigger,
      control: true,
      shift: shift,
      alt: alt,
    ).accepts(event, state);
  }
}

/// Ins, plus Alt+=: the «+» key, matched by its physical position, so it is the
/// same in every layout. A Mac has no Ins, so there the labels name ⌥=
/// ([AppCommands.hint]). The other systems accept both, so a user who changes
/// computers keeps the habit.
class CreateActivator extends SingleActivator {
  const CreateActivator({super.shift}) : super(LogicalKeyboardKey.insert);

  /// The same key where the keyboard has no Ins.
  SingleActivator get pair => shift
      ? const SingleActivator(LogicalKeyboardKey.equal, alt: true, shift: true)
      : const SingleActivator(LogicalKeyboardKey.equal, alt: true);

  @override
  bool accepts(KeyEvent event, HardwareKeyboard state) =>
      super.accepts(event, state) ||
      // By the place: ⌥ of a Mac makes another character of the key.
      (event is! KeyUpEvent &&
          event.physicalKey == PhysicalKeyboardKey.equal &&
          state.isAltPressed &&
          !state.isControlPressed &&
          !state.isMetaPressed &&
          state.isShiftPressed == shift);
}
