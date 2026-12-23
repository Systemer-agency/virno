// The window around the app: on an iPhone the page is drawn under the cut-out
// and the bottom bar (`viewport-fit=cover`), and the app keeps inside the safe
// area the browser reports; on an ordinary screen nothing moves. The title bar
// of an installed web app and the status bar of a phone take the colour of the
// top bar of the theme.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/tokens/ds_colors.dart';
import 'package:oblik/core/ui/window_frame/window_frame.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

Color _topBar(AppThemeVariant variant) =>
    AppTheme.of(variant).extension<DsColors>()!.topBarBackground;

void main() {
  for (final (name, window) in [
    ('1280×700', const Size(1280, 700)),
    ('a phone', WindowSize.phone),
  ]) {
    testWidgets('$name without insets: the app takes the whole window', (
      tester,
    ) async {
      FakeWindow.install();
      final app = await pumpApp(tester, standardRpc(), window: window);
      expect(app.screen.windowFrame.contentRect, Offset.zero & window);
    });
  }

  testWidgets('an iPhone upright and turned: the app keeps inside the safe '
      'area and is not built anew', (tester) async {
    const upright = EdgeInsets.only(top: 47, bottom: 34);
    const turned = EdgeInsets.only(left: 47, right: 47, bottom: 21);
    final fake = FakeWindow.install(insets: upright);
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: WindowSize.phone,
      location: '/documents',
    );
    final WindowFrameHarness frame = app.screen.windowFrame;
    expect(
      frame.contentRect,
      Rect.fromLTRB(
        0,
        47,
        WindowSize.phone.width,
        WindowSize.phone.height - 34,
      ),
    );
    final content = frame.content;

    tester.view.physicalSize = WindowSize.phoneLandscape;
    await fake.turn(tester, turned);
    expect(
      frame.contentRect,
      Rect.fromLTRB(
        47,
        0,
        WindowSize.phoneLandscape.width - 47,
        WindowSize.phoneLandscape.height - 21,
      ),
    );
    expect(frame.content, same(content));
    expect(app.location, '/documents');

    await fake.turn(tester, EdgeInsets.zero);
    expect(frame.contentRect, Offset.zero & WindowSize.phoneLandscape);
  });

  testWidgets('the window takes the colour of the top bar of the theme, and '
      'a new one when the theme changes', (tester) async {
    final fake = FakeWindow.install();
    Widget app(AppThemeVariant variant) => MaterialApp(
      theme: AppTheme.of(variant),
      builder: (context, child) => WindowFrame(child: child!),
      home: const SizedBox.expand(),
    );
    await tester.pumpWidget(app(AppThemeVariant.chekchek));
    expect(fake.colors, [_topBar(AppThemeVariant.chekchek)]);

    await tester.pumpWidget(app(AppThemeVariant.evening));
    await tester.pumpAndSettle();
    expect(fake.colors.last, _topBar(AppThemeVariant.evening));
    expect(
      _topBar(AppThemeVariant.evening),
      isNot(_topBar(AppThemeVariant.chekchek)),
    );
  });
}
