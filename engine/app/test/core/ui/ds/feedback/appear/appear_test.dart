// Tests `DsAppear` and `DsBannerStack` («Поява банера»): a banner present at
// the first build is simply there; one that appears later grows and fades in
// over bannerIn; one that leaves fades and folds away over bannerOut, taking no
// taps meanwhile, and the strips under it move up smoothly. With system
// animations off everything happens immediately.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

const double _strip = 40;

Widget _banner(String key) =>
    SizedBox(key: Key(key), height: _strip, child: Text(key));

Future<void> _pump(
  WidgetTester tester,
  Widget child, {
  bool noAnimations = false,
}) => tester.pumpWidget(
  MaterialApp(
    theme: AppTheme.of(),
    home: MediaQuery(
      data: MediaQueryData(disableAnimations: noAnimations),
      child: Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(width: 600, child: child),
        ),
      ),
    ),
  ),
);

DsAppearHarness _appear(WidgetTester tester) =>
    ScreenHarness(tester).first(DsAppearHarness.kind);

DsBannerStackHarness _stack(WidgetTester tester) =>
    ScreenHarness(tester).first(DsBannerStackHarness.kind);

void main() {
  group('DsAppear', () {
    testWidgets('there at the first build: simply there', (tester) async {
      await _pump(tester, DsAppear(child: _banner('a')));
      expect(_appear(tester).presence, 1);
      expect(_appear(tester).isMoving, isFalse);
      expect(_appear(tester).height, _strip);
    });

    testWidgets('appears smoothly and goes smoothly, taking no taps while '
        'it goes', (tester) async {
      await _pump(tester, const DsAppear(child: null));
      expect(_appear(tester).height, 0);
      await _pump(tester, DsAppear(child: _banner('a')));
      await tester.pump(DsDuration.bannerIn ~/ 3);
      final a = _appear(tester);
      expect(a.isMoving, isTrue);
      expect(a.height, inExclusiveRange(0, _strip));
      expect(a.takesTaps, isTrue);
      // Its fade draws through its own layer only while it moves.
      final fade = ScreenHarness(tester).first(DsFadeHarness.kind);
      expect(fade.opacity, inExclusiveRange(0, 1));
      expect(fade.isComposited, isTrue);
      await tester.pump(DsDuration.bannerIn);
      expect(a.height, _strip);
      // Once fully visible, the banner keeps no layer of its own, because
      // pixels inside a layer would be snapped.
      expect(fade.opacity, 1);
      expect(fade.isComposited, isFalse);
      await _pump(tester, const DsAppear(child: null));
      await tester.pump(DsDuration.bannerOut ~/ 2);
      expect(a.height, inExclusiveRange(0, _strip));
      expect(a.takesTaps, isFalse);
      expect(a.text, 'a');
      await tester.pump(DsDuration.bannerOut);
      expect(a.height, 0);
      expect(a.text, '');
    });

    testWidgets('animateFirst brings in a child there at the first build', (
      tester,
    ) async {
      await _pump(tester, DsAppear(animateFirst: true, child: _banner('a')));
      await tester.pump();
      expect(_appear(tester).isMoving, isTrue);
      await tester.pumpAndSettle();
      expect(_appear(tester).height, _strip);
    });

    testWidgets('with the animations off it is there and gone at once', (
      tester,
    ) async {
      await _pump(tester, const DsAppear(child: null), noAnimations: true);
      await _pump(tester, DsAppear(child: _banner('a')), noAnimations: true);
      await tester.pump();
      expect(_appear(tester).height, _strip);
      await _pump(tester, const DsAppear(child: null), noAnimations: true);
      await tester.pump();
      expect(_appear(tester).height, 0);
    });
  });

  group('DsBannerStack', () {
    testWidgets('a strip added later comes in, a strip removed goes away in '
        'its place, then is forgotten', (tester) async {
      await _pump(tester, DsBannerStack(children: [_banner('a')]));
      expect(_stack(tester).height, _strip);
      await _pump(
        tester,
        DsBannerStack(children: [_banner('a'), _banner('b')]),
      );
      await tester.pump(DsDuration.bannerIn ~/ 3);
      expect(_stack(tester).height, inExclusiveRange(_strip, 2 * _strip));
      await tester.pumpAndSettle();
      expect(_stack(tester).height, 2 * _strip);
      // «a» leaves: it is still drawn above «b» while it folds.
      await _pump(tester, DsBannerStack(children: [_banner('b')]));
      await tester.pump(DsDuration.bannerOut ~/ 2);
      expect(_stack(tester).stripKeys, [const Key('a'), const Key('b')]);
      expect(_stack(tester).strips.first.takesTaps, isFalse);
      expect(_stack(tester).height, inExclusiveRange(_strip, 2 * _strip));
      await tester.pumpAndSettle();
      expect(_stack(tester).stripKeys, [const Key('b')]);
      expect(_stack(tester).height, _strip);
    });

    testWidgets('a strip that comes while the person types: the field '
        'keeps the keyboard and every key, Tab goes on to the next field', (
      tester,
    ) async {
      final shown = ValueNotifier(false);
      addTearDown(shown.dispose);
      await _pump(
        tester,
        ValueListenableBuilder<bool>(
          valueListenable: shown,
          builder: (_, show, _) => Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              DsBannerStack(
                children: [
                  if (show)
                    TextButton(
                      key: const Key('strip'),
                      onPressed: () {},
                      child: const Text('Смуга'),
                    ),
                ],
              ),
              const TextField(key: Key('first'), autofocus: true),
              const TextField(key: Key('second')),
            ],
          ),
        ),
      );
      await tester.pump();
      final screen = ScreenHarness(tester);
      TextFieldHarness field(String key) =>
          screen.byKey(TextFieldHarness.kind, Key(key));
      await screen.keys.typeAtCaret('12', settle: false);
      shown.value = true;
      await tester.pump();
      await tester.pump(DsDuration.bannerIn ~/ 3);
      expect(_appear(tester).isMoving, isTrue);
      await screen.keys.typeAtCaret('3', settle: false);
      await tester.pump();
      expect(field('first').hasFocus, isTrue);
      expect(field('first').text, '123');
      // The strip appeared above, so Tab goes on down the form instead of back
      // to the strip.
      await screen.keys.send(LogicalKeyboardKey.tab);
      await tester.pump();
      expect(field('second').hasFocus, isTrue);
      await tester.pumpAndSettle();
    });

    testWidgets('one strip takes the place of another: the old one goes as '
        'the new one comes', (tester) async {
      await _pump(tester, DsBannerStack(children: [_banner('stale')]));
      await _pump(tester, DsBannerStack(children: [_banner('error')]));
      await tester.pump(DsDuration.bannerOut ~/ 2);
      expect(_stack(tester).stripKeys, [
        const Key('stale'),
        const Key('error'),
      ]);
      await tester.pumpAndSettle();
      expect(_stack(tester).stripKeys, [const Key('error')]);
      expect(_stack(tester).height, _strip);
    });

    testWidgets('a strip that comes back while it goes comes back in place', (
      tester,
    ) async {
      await _pump(
        tester,
        DsBannerStack(children: [_banner('a'), _banner('b')]),
      );
      await _pump(tester, DsBannerStack(children: [_banner('b')]));
      await tester.pump(DsDuration.bannerOut ~/ 2);
      await _pump(
        tester,
        DsBannerStack(children: [_banner('a'), _banner('b')]),
      );
      await tester.pumpAndSettle();
      expect(_stack(tester).stripKeys, [const Key('a'), const Key('b')]);
      expect(_stack(tester).height, 2 * _strip);
    });

    testWidgets('strips without a key are known by their type and turn', (
      tester,
    ) async {
      await _pump(
        tester,
        const DsBannerStack(children: [Text('один'), SizedBox(height: 10)]),
      );
      await _pump(
        tester,
        const DsBannerStack(children: [Text('інший'), SizedBox(height: 10)]),
      );
      await tester.pump();
      // The same slot, so nothing moves.
      expect(_stack(tester).strips.first.isMoving, isFalse);
      expect(_stack(tester).strips.first.text, 'інший');
    });

    testWidgets('with the animations off a removed strip is gone at once', (
      tester,
    ) async {
      await _pump(
        tester,
        DsBannerStack(children: [_banner('a'), _banner('b')]),
        noAnimations: true,
      );
      await _pump(
        tester,
        DsBannerStack(children: [_banner('b')]),
        noAnimations: true,
      );
      await tester.pump();
      expect(_stack(tester).height, _strip);
      await tester.pump();
      expect(_stack(tester).stripKeys, [const Key('b')]);
    });
  });
}
