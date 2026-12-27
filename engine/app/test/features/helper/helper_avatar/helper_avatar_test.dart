// The avatar of the helper: its face follows the mood, it moves only while it
// thinks and while the mood changes, and not at all with «less motion».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/helper/helper_avatar/helper_avatar.dart';

import '../../../core/ui/ds/gallery_harness.dart';
import 'helper_avatar_harness.dart';

void main() {
  Future<HelperAvatarHarness> pump(
    WidgetTester tester,
    AvatarMood mood, {
    bool still = false,
    Color? icons,
  }) async {
    final screen = await pumpComponent(
      tester,
      IconTheme.merge(
        data: IconThemeData(color: icons),
        child: HelperAvatar(size: 72, mood: mood, still: still),
      ),
      settle: false,
    );
    return screen.first(HelperAvatarHarness.kind);
  }

  testWidgets('waits without moving, changes its face, then rests', (
    tester,
  ) async {
    var avatar = await pump(tester, AvatarMood.calm);
    expect(avatar.size, const Size.square(72));
    await avatar.settle();
    expect(avatar.isMoving, isFalse);

    final changed = avatar.watchDrawing();
    avatar = await pump(tester, AvatarMood.pleased);
    await avatar.pump(const Duration(milliseconds: 80));
    expect(changed(), isTrue);
    await avatar.settle();
    expect(avatar.isMoving, isFalse);
  });

  testWidgets('its eyes go along the lines while it thinks, and stop after', (
    tester,
  ) async {
    var avatar = await pump(tester, AvatarMood.thinking);
    final changed = avatar.watchDrawing();
    await avatar.pump(const Duration(milliseconds: 400));
    expect(changed(), isTrue);
    expect(avatar.isMoving, isTrue);
    avatar = await pump(tester, AvatarMood.calm);
    await avatar.settle();
    expect(avatar.isMoving, isFalse);
  });

  testWidgets('with «less motion» and on a button the face changes at once', (
    tester,
  ) async {
    var avatar = await pump(tester, AvatarMood.calm, still: true);
    final onButton = avatar.watchDrawing();
    avatar = await pump(tester, AvatarMood.thinking, still: true);
    expect(onButton(), isTrue);
    // An avatar that reads would never settle.
    await avatar.settle();
    expect(avatar.isMoving, isFalse);

    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await pump(tester, AvatarMood.calm);
    final reduced = avatar.watchDrawing();
    avatar = await pump(tester, AvatarMood.thinking);
    expect(reduced(), isTrue);
    await avatar.settle();
    expect(avatar.isMoving, isFalse);
  });

  testWidgets('the sheet is dark among dark icons and light among light ones, '
      'as on the ink of the top bar', (tester) async {
    var avatar = await pump(tester, AvatarMood.calm, icons: Colors.black);
    expect(avatar.sheetLight, lessThan(avatar.faceLight));
    avatar = await pump(tester, AvatarMood.calm, icons: Colors.white);
    expect(avatar.sheetLight, greaterThan(avatar.faceLight));
  });

  test('every mood has a face of its own', () {
    final faces = {for (final m in AvatarMood.values) AvatarFace.of(m)};
    expect(faces, hasLength(AvatarMood.values.length));
  });

  test('a blink closes the eyes and opens them; the look goes along the line '
      'and comes back', () {
    final face = AvatarFace.of(AvatarMood.thinking);
    expect(face.moved(blink: 0, line: 0), face);
    expect(face.moved(blink: 0.5, line: 0).eyes, closeTo(0, 1e-9));
    expect(face.moved(blink: 1, line: 0).eyes, closeTo(face.eyes, 1e-9));
    expect(face.moved(blink: 0, line: 0.8).lookX, closeTo(1, 1e-9));
    expect(face.moved(blink: 0, line: 1).lookX, closeTo(face.lookX, 1e-9));
  });
}
