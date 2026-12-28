// Harness for the module docks (`ShellDockArea`): the open panel, its header,
// its edge, the scrim over the page and the focus.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/shell_dock_area/shell_dock_area.dart';

import '../../../harness_core/harness.dart';

class ShellDockAreaHarness extends Harness {
  ShellDockAreaHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ShellDockAreaHarness>(
    'панелі модулів',
    _isArea,
    ShellDockAreaHarness.new,
  );

  static bool _isArea(Widget w) => w is ShellDockArea;

  ShellDockAreaState get _state => stateAs<ShellDockAreaState>();

  /// The dock on the screen now; `null` if there is none.
  String? get shownDock => _state.isShown ? _state.openDock : null;

  /// The dock kept open (also one restored and not shown over the page).
  String? get openDock => _state.openDock;

  /// Whether the panel is over the page (a phone, a narrow area).
  bool get isOverlay => _state.isOverlay;

  /// Whether the keyboard focus is in the panel.
  bool get panelHasFocus => _state.hasFocus;

  /// Whether the panel is on its way in or out.
  bool get isMoving => _state.isMoving;

  /// Whether the panel of a dock is over a dialog.
  bool get isOverDialog => _state.isOverDialog;

  /// The handle of the sheet of a floating dock on a phone.
  WidgetHarness get grip =>
      screen.byKey(WidgetHarness.kind, const Key('shell-dock-grip'));

  /// Pulls the sheet of a floating dock down by its handle.
  Future<void> pullDown() async {
    await tester.drag(grip.root, const Offset(0, 300));
    await settle();
  }

  /// The panel of dock [id] over a dialog (a separate dialog).
  WidgetHarness overDialogPanel(String id) =>
      screen.byKey(WidgetHarness.kind, ValueKey('shell-dock-over-dialog-$id'));

  /// «←» / «Закрити панель» of the panel of dock [id] over a dialog.
  ButtonHarness overDialogClose(String id) =>
      screen.byKey(ButtonHarness.kind, Key('shell-dock-close-$id'));

  /// The mark the module supplies before the name in the header of dock [id]
  /// (`shell-dock-mark-<id>`), in the shell or over a dialog.
  WidgetHarness headerMark(String id) =>
      screen.byKey(WidgetHarness.kind, Key('shell-dock-mark-$id'));

  /// How opaque the scrim behind a panel over the page is, 0…1.
  double get scrimOpacity {
    for (final e in descendantsOf(element)) {
      if (e.widget case ModalBarrier(:final key, :final color?)
          when key == const ValueKey('shell-dock-scrim')) {
        return color.a;
      }
    }
    return 0;
  }

  /// The key of the dock [id] pressed with no frame after it: the motion of
  /// the panel is still to come.
  Future<void> pressKeyOnly(LogicalKeyboardKey key) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(key);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  }

  /// [key] alone pressed with no frame after it.
  Future<void> pressOnly(LogicalKeyboardKey key) => tester.sendKeyEvent(key);

  /// [text] typed key by key with no frame after it.
  Future<void> typeOnly(String text) => keys.typeKeys(text, settle: false);

  /// The share of the area that dock [id] takes beside the page.
  double fractionOf(String id) => _state.fractionOf(id);

  /// The panel of dock [id] (`shell-dock-<id>`): header and content.
  WidgetHarness panel(String id) =>
      byKey(WidgetHarness.kind, ValueKey('shell-dock-$id'));

  /// «Закрити панель» of the dock [id].
  ButtonHarness closeButton(String id) =>
      byKey(ButtonHarness.kind, Key('shell-dock-close-$id'));

  /// The edge of the panel beside the page (`shell-dock-edge`).
  WidgetHarness get edge =>
      byKey(WidgetHarness.kind, const Key('shell-dock-edge'));

  /// The scrim over the page behind a panel over it.
  WidgetHarness get scrim =>
      byKey(WidgetHarness.kind, const Key('shell-dock-scrim'));

  /// The box of the whole area (the page and the panel).
  Rect get areaRect => rect;

  /// Drags the edge of the panel by [offset] with the test mouse, then waits
  /// until the width is saved ([waitForSave]).
  Future<void> dragEdge(Offset offset) async {
    final mouse = await HarnessMouse.of(tester);
    await mouse.moveTo(edge.center);
    await mouse.down(edge.center);
    await mouse.moveBy(offset);
    await mouse.up();
    await settle();
    await waitForSave();
  }

  /// Types the digits [first] into the cell under the cursor (the first one
  /// starts its edit), then Ctrl+Shift+[key] and [after], all with no frame in
  /// between, as a fast typist does.
  Future<void> typeThenKeyThenType(
    String first,
    LogicalKeyboardKey key,
    String after,
  ) async {
    await keys.typeKeys(first, settle: false);
    await keyThenType(key, after);
  }

  /// The pause after which a changed width is written to `ui.prefs`.
  Future<void> waitForSave() async {
    await tester.pump(
      ShellDockArea.saveDelay + const Duration(milliseconds: 100),
    );
    await settle();
  }

  /// Alt+Shift+← pressed [times] without a pause (no frame, no time in
  /// between), as a key held down repeats.
  Future<void> widerQuickly(int times) async {
    for (var i = 0; i < times; i++) {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    }
    await tester.pump();
  }

  /// Ctrl+Shift+[key] and immediately [text] key by key, with no frame in
  /// between, like a user who presses the panel key and types right away. Then
  /// the frames settle.
  Future<void> keyThenType(LogicalKeyboardKey key, String text) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(key);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await keys.typeKeys(text, settle: false);
    await settle();
  }

  /// «Назад» of the browser: the browser shows the entry [entry] (the
  /// address and the state of the router) and tells the router.
  Future<void> browserBack(RouteInformation entry) async {
    await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      SystemChannels.navigation.name,
      SystemChannels.navigation.codec.encodeMethodCall(
        MethodCall('pushRouteInformation', {
          'location': entry.uri.toString(),
          'state': entry.state,
        }),
      ),
      (_) {},
    );
    await settle();
  }

  /// A click on the edge gives it the focus (← → change the width).
  Future<void> focusEdge() => edge.tap();

  /// A tap on the scrim, at the left of the window (away from the panel).
  Future<void> tapScrim() async {
    await tester.tapAt(Offset(areaRect.left + 8, areaRect.center.dy));
    await settle();
  }
}
