import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart' show HardwareKeyboard;
import 'package:flutter/widgets.dart';

/// The mouse click that opens the menu of [child]: the right button, and on a
/// Mac also Ctrl+click. [onMenu] gets the pointer position **at the press**, as
/// a desktop program opens its menu, not at the release.
///
/// The only place a right click lives in the app (enforced by
/// `test/architecture/menu_click_test.dart`):
/// - **at the press, every time.** The web client turns off the browser's menu
///   (`BrowserContextMenu.disableContextMenu`, `bootstrap.dart`), so the
///   right-button press reaches the app whole. Otherwise the browser's menu
///   would open at the press and take the release: the app would hear the
///   release only with the next move after that menu closed, far from the
///   press, and a right-button tap that moved farther than a tap may would open
///   no menu of ours at all («наше після, й то не завжди»);
/// - **the innermost place wins.** A right press alone in the arena (the usual
///   case: a scroll, a click and a double click take only the left button)
///   opens the menu immediately; a text field inside that wants the right
///   button for its own menu (Вирізати / Копіювати / Вставити) gets it;
/// - **Ctrl+click on a Mac** is the right click of its one-button mouse and
///   trackpad, as everywhere in macOS. It wins the arena at the press, so the
///   click of the place under it (a cell that drills, a row that opens) does
///   not happen. Elsewhere Ctrl+click stays a click;
/// - **no node in the semantics tree.** A screen reader reaches the menu by
///   Shift+F10 and the menu key.
///
/// A finger opens the same menu with a long press: `FingerLongPress` beside
/// this one. A null [onMenu] turns it off without changing the tree (the edited
/// cell of a table part gives the right button to its text field).
class MenuClick extends StatelessWidget {
  const MenuClick({
    super.key,
    required this.onMenu,
    this.behavior = HitTestBehavior.translucent,
    required this.child,
  });

  /// Opens the menu at the global position of the press.
  final ValueChanged<Offset>? onMenu;

  /// How it takes hits; by default it does not block what is below it (it adds
  /// a gesture, not an area).
  final HitTestBehavior behavior;
  final Widget child;

  /// Whether the press [event] opens a menu: the right button of any pointer,
  /// or Ctrl with the left button of a mouse on a Mac. A widget that handles
  /// its own `PointerDownEvent` (the selection of a row or a range) asks this,
  /// so that a Ctrl+click on a Mac does there what the right button does, not
  /// what the left one does.
  static bool opensMenu(PointerDownEvent event) {
    if (event.buttons == kSecondaryButton) return true;
    return event.kind == PointerDeviceKind.mouse &&
        event.buttons == kPrimaryButton &&
        defaultTargetPlatform == TargetPlatform.macOS &&
        HardwareKeyboard.instance.isControlPressed;
  }

  @override
  Widget build(BuildContext context) {
    final onMenu = this.onMenu;
    return RawGestureDetector(
      behavior: behavior,
      excludeFromSemantics: true,
      gestures: {
        if (onMenu != null)
          _MenuClickRecognizer:
              GestureRecognizerFactoryWithHandlers<_MenuClickRecognizer>(
                () => _MenuClickRecognizer(debugOwner: this),
                (r) => r.onMenu = onMenu,
              ),
      },
      child: child,
    );
  }
}

/// Takes a [MenuClick.opensMenu] press and calls [onMenu] when it wins the
/// arena: immediately when it is alone there or for Ctrl+click (it claims the
/// press), and at the release when a text field inside also asked for the right
/// button and lost it to this one.
class _MenuClickRecognizer extends OneSequenceGestureRecognizer {
  _MenuClickRecognizer({super.debugOwner});

  ValueChanged<Offset>? onMenu;

  /// The press under way: its pointer and global place.
  int? _pointer;
  Offset _at = Offset.zero;

  @override
  bool isPointerAllowed(PointerDownEvent event) =>
      onMenu != null &&
      super.isPointerAllowed(event) &&
      MenuClick.opensMenu(event);

  @override
  void addAllowedPointer(PointerDownEvent event) {
    super.addAllowedPointer(event);
    _pointer = event.pointer;
    _at = event.position;
    // Ctrl+click is the left button, so the click of the place below is in the
    // arena too and must not win
    if (event.buttons == kPrimaryButton) {
      resolve(GestureDisposition.accepted);
    }
  }

  @override
  void acceptGesture(int pointer) {
    super.acceptGesture(pointer);
    if (pointer != _pointer) return;
    _pointer = null;
    onMenu?.call(_at);
  }

  @override
  void rejectGesture(int pointer) {
    super.rejectGesture(pointer);
    if (pointer == _pointer) _pointer = null;
    stopTrackingPointer(pointer);
  }

  @override
  void handleEvent(PointerEvent event) {
    if (event is PointerUpEvent || event is PointerCancelEvent) {
      stopTrackingPointer(event.pointer);
    }
  }

  @override
  void didStopTrackingLastPointer(int pointer) {
    // A right press nobody took, still in the arena at the release, is ours:
    // the arena sweeps it to its first member, and a place inside comes first.
  }

  @override
  String get debugDescription => 'menu click';
}
