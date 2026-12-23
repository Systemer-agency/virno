// The sizes of the window a test pumps the app in (`pumpApp(window: …)`),
// those of the live checks on a phone and a tablet:
// `pumpApp(tester, rpc, window: WindowSize.phone)`.
import 'dart:ui' show Size;

abstract final class WindowSize {
  /// A phone held upright.
  static const phone = Size(390, 844);

  /// A phone held landscape.
  static const phoneLandscape = Size(844, 390);

  /// A tablet held upright.
  static const tablet = Size(820, 1180);

  /// A tablet held landscape.
  static const tabletLandscape = Size(1180, 820);
}
