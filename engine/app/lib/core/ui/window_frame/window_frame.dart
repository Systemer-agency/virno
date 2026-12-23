/// The window around the app: the safe area of the screen and the colour of the
/// window's own strips.
///
/// * **Safe area.** On an iPhone the screen cut-out and the bottom bar cover
///   the edges of a page drawn under them (`viewport-fit=cover`). Flutter's web
///   engine does not report them to the app (`MediaQuery.padding` stays zero on
///   the web), so the web reads the insets the browser gives the page
///   (`env(safe-area-inset-*)`), and [WindowFrame] keeps the app inside them.
///   On an ordinary screen they are zero and nothing moves.
/// * **The colour of the window.** The title bar of an installed web app on the
///   desktop and the status bar of a phone take `<meta name= "theme-color">`;
///   iOS 26 takes the background of the page. Both follow the top bar of the
///   chosen theme ([DsColors.topBarBackground]).
///
/// This works the same in a browser tab and in the window of an installed web
/// app. The desktop build draws its window itself, so there is nothing to do
/// there (`window_frame_io.dart`).
library;

import 'package:flutter/widgets.dart';

import '../ds/tokens/ds_colors.dart';
import 'window_frame_io.dart'
    if (dart.library.js_interop) 'window_frame_web.dart'
    as platform;

/// Watches the safe area of the window: [onChange] gets the insets immediately
/// and again whenever they change (the screen is turned). Returns a function
/// that stops watching.
typedef SafeAreaWatch = void Function() Function(
  void Function(EdgeInsets insets) onChange,
);

/// Keeps the app inside the safe area of the screen and gives the window the
/// colour of the top bar. It sits at the root of the app (`OblikApp`), above
/// the navigator, so pages, dialogs and menus all stay inside.
class WindowFrame extends StatefulWidget {
  const WindowFrame({super.key, required this.child});

  final Widget child;

  /// Watches the insets of the window; a test substitutes its own.
  static SafeAreaWatch watchSafeArea = platform.watchSafeArea;

  /// Colours the window's own strips [color]; a test substitutes its own.
  static void Function(Color color) setWindowColor = platform.setWindowColor;

  @override
  State<WindowFrame> createState() => _WindowFrameState();
}

class _WindowFrameState extends State<WindowFrame> {
  EdgeInsets _insets = EdgeInsets.zero;
  void Function()? _stop;
  Color? _color;

  @override
  void initState() {
    super.initState();
    var first = true;
    _stop = WindowFrame.watchSafeArea((insets) {
      if (first) {
        _insets = insets;
      } else if (mounted && insets != _insets) {
        setState(() => _insets = insets);
      }
    });
    first = false;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final color = DsColors.of(context).topBarBackground;
    if (color != _color) {
      _color = color;
      WindowFrame.setWindowColor(color);
    }
  }

  @override
  void dispose() {
    _stop?.call();
    super.dispose();
  }

  // The widgets are the same with and without insets, so turning the screen
  // does not rebuild the app.
  @override
  Widget build(BuildContext context) => ColoredBox(
    key: const Key('window-frame'),
    color: _color ?? DsColors.of(context).topBarBackground,
    child: Padding(padding: _insets, child: widget.child),
  );
}
