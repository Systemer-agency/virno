// The avatar of the helper: its face follows the mood, it breathes and blinks
// with pauses, greets once, speaks when an answer comes, and does not move at
// all with «less motion».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/helper/helper_avatar/avatar_face.dart';
import 'package:oblik/features/helper/helper_avatar/helper_avatar.dart';

import '../../../core/ui/ds/gallery_harness.dart';
import 'helper_avatar_harness.dart';

void main() {
  Future<HelperAvatarHarness> pump(
    WidgetTester tester,
    AvatarMood mood, {
    double size = HelperAvatar.large,
    bool still = false,
    bool greets = false,
    Color? icons,
  }) async {
    final screen = await pumpComponent(
      tester,
      IconTheme.merge(
        data: IconThemeData(color: icons),
        child: HelperAvatar(
          size: size,
          mood: mood,
          still: still,
          greets: greets,
        ),
      ),
      settle: false,
    );
    return screen.first(HelperAvatarHarness.kind);
  }

  final calm = AvatarFace.of(AvatarMood.calm);

  testWidgets('breathes and blinks, and lies still between the breaths', (
    tester,
  ) async {
    final avatar = await pump(tester, AvatarMood.calm);
    expect(avatar.size, const Size.square(HelperAvatar.large));
    await avatar.settle();
    expect(avatar.isMoving, isFalse);
    expect(avatar.face, calm);

    await avatar.pump(DsDuration.avatarPause);
    final breath = await avatar.watch(DsDuration.avatarBreath);
    expect(breath.map((f) => f.lift), contains(greaterThan(0.9)));
    expect(breath.map((f) => f.eyes), contains(lessThan(0.3)));
    await avatar.pump(const Duration(milliseconds: 100));
    expect(avatar.isMoving, isFalse);
    expect(avatar.face, calm);

    // The next breath comes with a glance aside.
    await avatar.pump(DsDuration.avatarPause);
    final next = await avatar.watch(DsDuration.avatarBreath);
    expect(next.map((f) => f.lookX), contains(closeTo(-1, 1e-6)));
  });

  testWidgets('a small one only blinks, with long pauses', (tester) async {
    final avatar = await pump(tester, AvatarMood.calm, size: 28);
    await avatar.pump(DsDuration.avatarLongPause ~/ 2);
    expect(avatar.isMoving, isFalse);
    await avatar.pump(DsDuration.avatarLongPause ~/ 2);
    final blink = await avatar.watch(DsDuration.avatarBlink);
    expect(blink.map((f) => f.eyes), contains(lessThan(0.3)));
    expect(blink.map((f) => f.lift), everyElement(0));
    await avatar.pump(const Duration(milliseconds: 50));
    expect(avatar.isMoving, isFalse);
  });

  testWidgets('waves its hand once when it greets', (tester) async {
    final avatar = await pump(tester, AvatarMood.calm, greets: true);
    final hello = await avatar.watch(DsDuration.avatarWave);
    expect(hello.map((f) => f.arm), contains(1));
    expect(hello.map((f) => f.wave), contains(greaterThan(8)));
    expect(hello.map((f) => f.wave), contains(lessThan(-8)));
    final after = await avatar.watch(const Duration(seconds: 10));
    expect(after.map((f) => f.arm), everyElement(0));
  });

  testWidgets('its eyes go along the lines and the ring turns while it thinks, '
      'and stop after', (tester) async {
    var avatar = await pump(tester, AvatarMood.calm);
    avatar = await pump(tester, AvatarMood.thinking);
    final work = await avatar.watch(DsDuration.avatarWork);
    expect(work.map((f) => f.turn), contains(greaterThan(0.9)));
    expect(work.map((f) => f.lookX), contains(greaterThan(0.6)));
    expect(work.map((f) => f.lookX), contains(lessThan(-0.6)));
    expect(avatar.isMoving, isTrue);
    avatar = await pump(tester, AvatarMood.calm);
    await avatar.settle();
    expect(avatar.isMoving, isFalse);
    expect(avatar.face, calm);
  });

  testWidgets('speaks when the answer comes, then is glad of it; shakes its '
      'head when there is none', (tester) async {
    var avatar = await pump(tester, AvatarMood.thinking);
    avatar = await pump(tester, AvatarMood.pleased);
    final words = await avatar.watch(DsDuration.avatarTalk);
    expect(words.map((f) => f.open), contains(greaterThan(0.6)));
    expect(words.map((f) => f.open), contains(lessThan(0.25)));
    await avatar.settle();
    expect(avatar.face, AvatarFace.of(AvatarMood.pleased));

    avatar = await pump(tester, AvatarMood.concerned);
    final no = await avatar.watch(DsDuration.avatarShake);
    expect(no.map((f) => f.tilt), contains(greaterThan(2)));
    expect(no.map((f) => f.tilt), contains(lessThan(-2)));
    await avatar.settle();
    expect(avatar.face, AvatarFace.of(AvatarMood.concerned));
  });

  testWidgets('with «less motion» and as a sign the face changes at once and '
      'nothing else moves', (tester) async {
    Future<void> check({required bool still}) async {
      var avatar = await pump(
        tester,
        AvatarMood.calm,
        still: still,
        greets: true,
      );
      expect(avatar.face, calm);
      for (final mood in AvatarMood.values) {
        avatar = await pump(tester, mood, still: still);
        final faces = await avatar.watch(const Duration(seconds: 9));
        expect(faces, everyElement(AvatarFace.of(mood).atRest));
        expect(avatar.isMoving, isFalse);
      }
      await tester.pumpWidget(const SizedBox());
    }

    await check(still: true);
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await check(still: false);
  });

  testWidgets('the ring is dark among dark icons and light among light ones, '
      'as on the ink of the top bar', (tester) async {
    var avatar = await pump(tester, AvatarMood.calm, icons: Colors.black);
    expect(avatar.ringLight, lessThan(0.2));
    avatar = await pump(tester, AvatarMood.calm, icons: Colors.white);
    expect(avatar.ringLight, greaterThan(0.8));
  });

  test('every mood has a face of its own, at rest with a whole ring or '
      'none', () {
    final faces = {for (final m in AvatarMood.values) AvatarFace.of(m).atRest};
    expect(faces, hasLength(AvatarMood.values.length));
    expect(faces.map((f) => f.ring), everyElement(anyOf(0, 1)));
  });

  test('what is done once starts and ends with the face of the mood', () {
    for (final mood in AvatarMood.values) {
      final face = AvatarFace.of(mood);
      for (final t in [0.0, 1.0]) {
        for (final moved in [
          face.blinking(t),
          face.greeting(t),
          face.talking(t),
          face.shaking(t),
          for (var n = 0; n < 12; n++) face.breathing(t, n),
        ]) {
          expect(moved.eyes, closeTo(face.eyes, 1e-6));
          expect(moved.joy, closeTo(face.joy, 1e-6));
          expect(moved.open, closeTo(face.open, 1e-6));
          expect(moved.tilt, closeTo(face.tilt, 1e-6));
          expect(moved.lookX, closeTo(face.lookX, 1e-6));
          expect(moved.arm, 0);
          expect(moved.lift, closeTo(0, 1e-6));
        }
      }
    }
  });
}
