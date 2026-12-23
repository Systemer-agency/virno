import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/window_frame/window_frame.dart';

import '../../../harness_core/core.dart';

/// [WindowFrame]: the safe area the app is kept inside and the colour the
/// window got.
class WindowFrameHarness extends Harness {
  WindowFrameHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<WindowFrameHarness>(
    'рамка вікна',
    _isFrame,
    WindowFrameHarness.new,
  );

  static bool _isFrame(Widget w) => w is WindowFrame;

  Finder get _content => find
      .descendant(
        of: root,
        matching: find.byWidget(tester.widget<WindowFrame>(root).child),
      )
      .first;

  /// Where the app is drawn: the window without the safe-area insets.
  Rect get contentRect => tester.getRect(_content);

  /// The element of the app under the frame: the same one while the app is
  /// not built anew.
  Element get content => tester.element(_content);
}

/// The window of a browser under the app, for a test: the safe-area insets
/// it reports and the colours the app gives it ([WindowFrame.watchSafeArea],
/// [WindowFrame.setWindowColor]).
class FakeWindow {
  FakeWindow._();

  void Function(EdgeInsets insets)? _onChange;
  EdgeInsets _insets = EdgeInsets.zero;

  /// The colours the window was given, the first first.
  final colors = <Color>[];

  /// Puts a window under the app pumped after it, till the end of the test;
  /// its insets start at [insets].
  static FakeWindow install({EdgeInsets insets = EdgeInsets.zero}) {
    final window = FakeWindow._().._insets = insets;
    final watch = WindowFrame.watchSafeArea;
    final setColor = WindowFrame.setWindowColor;
    WindowFrame.watchSafeArea = (onChange) {
      window._onChange = onChange;
      onChange(window._insets);
      return () => window._onChange = null;
    };
    WindowFrame.setWindowColor = window.colors.add;
    addTearDown(() {
      WindowFrame.watchSafeArea = watch;
      WindowFrame.setWindowColor = setColor;
    });
    return window;
  }

  /// The screen turned: the browser reports [insets].
  Future<void> turn(WidgetTester tester, EdgeInsets insets) async {
    _insets = insets;
    _onChange?.call(insets);
    await tester.pumpAndSettle();
  }
}

/// The frame of the app on any harness.
extension WindowFrameLookup on Harness {
  WindowFrameHarness get windowFrame => screen.first(WindowFrameHarness.kind);
}
