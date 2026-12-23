// Tests `MenuClick`: the right button opens a place's menu on press, the first
// time and every time; on a Mac Ctrl+click does so too, without the place's own
// click happening under it; a text field inside keeps the right button for its
// own menu.
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/input_mode/menu_click/menu_click.dart';

import '../../ds/gallery_harness.dart';
import 'menu_click_harness.dart';

void main() {
  late List<String> heard;

  /// A place with its own click (a cell that drills down) and a menu.
  Future<MenuClickHarness> pump(
    WidgetTester tester, {
    bool on = true,
    Widget child = const SizedBox(width: 200, height: 40),
  }) async {
    heard = [];
    final screen = await pumpComponent(
      tester,
      GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () => heard.add('tap'),
        child: MenuClick(
          onMenu: on ? (_) => heard.add('menu') : null,
          child: child,
        ),
      ),
    );
    return screen.first(MenuClickHarness.kind);
  }

  testWidgets('the right button: the menu at the press, before the release', (
    tester,
  ) async {
    final place = await pump(tester);
    late List<String> atPress;
    await place.rightPress(() async => atPress = [...heard]);
    expect(atPress, ['menu']);
    expect(heard, ['menu'], reason: 'the release opens no second menu');
  });

  testWidgets('the menu every time, from the first press', (tester) async {
    final place = await pump(tester);
    for (var i = 0; i < 3; i++) {
      await place.rightClick();
    }
    expect(heard, ['menu', 'menu', 'menu']);
  });

  testWidgets('the place of the press reaches the menu', (tester) async {
    Offset? at;
    final screen = await pumpComponent(
      tester,
      MenuClick(
        onMenu: (p) => at = p,
        child: const SizedBox(width: 200, height: 40),
      ),
    );
    final place = screen.first(MenuClickHarness.kind);
    await place.rightClick();
    expect(at, place.center);
  });

  testWidgets('the left button is the click of the place', (tester) async {
    final place = await pump(tester);
    await place.click();
    expect(heard, ['tap']);
  });

  testWidgets('without a callback it is off', (tester) async {
    final place = await pump(tester, on: false);
    await place.rightClick();
    await place.click();
    expect(heard, ['tap']);
  });

  testWidgets(
    'on a Mac Ctrl+click opens the menu and the place does not drill',
    (tester) async {
      final place = await pump(tester);
      await place.ctrlClick();
      expect(heard, ['menu']);
      await place.click();
      expect(heard, ['menu', 'tap']);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets('elsewhere Ctrl+click stays a click', (tester) async {
    final place = await pump(tester);
    await place.ctrlClick();
    expect(heard, ['tap']);
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

  // Ctrl+left on a Mac is covered by the `ctrlClick()` tests above.
  test('MenuClick.opensMenu: the right button, not the left one alone', () {
    PointerDownEvent down(int buttons) =>
        PointerDownEvent(kind: PointerDeviceKind.mouse, buttons: buttons);
    expect(MenuClick.opensMenu(down(kSecondaryButton)), isTrue);
    expect(MenuClick.opensMenu(down(kPrimaryButton)), isFalse);
    debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
    try {
      expect(MenuClick.opensMenu(down(kPrimaryButton)), isFalse);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('a text field inside keeps the right button for its own menu', (
    tester,
  ) async {
    final controller = TextEditingController(text: 'Сума');
    addTearDown(controller.dispose);
    final place = await pump(
      tester,
      child: SizedBox(width: 200, child: TextField(controller: controller)),
    );
    await place.rightClick();
    expect(heard, isEmpty);
  });
}
