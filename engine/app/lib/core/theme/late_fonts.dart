import 'package:flutter/services.dart';

import '../ui/ds/tokens/ds_tokens.dart';

/// The fonts the first screen does not need: the italics of the text font and
/// the machine font (`DsFont.mono`).
///
/// A browser downloads every font listed under `fonts:` in `pubspec.yaml`
/// before the client draws its first frame. These four files are half of all
/// the bytes of the fonts, and only a few places show them (a term of the help,
/// JSON, XML), so they are plain assets there and [load] brings them in after
/// the first frame. A text already on screen in one of them is drawn again when
/// its font arrives.
abstract final class LateFonts {
  /// The files by the family they belong to.
  static const files = {
    DsFont.text: [
      'assets/fonts/LiberationSans-Italic.ttf',
      'assets/fonts/LiberationSans-BoldItalic.ttf',
    ],
    DsFont.mono: [
      'assets/fonts/LiberationMono-Regular.ttf',
      'assets/fonts/LiberationMono-Bold.ttf',
    ],
  };

  /// Loads the fonts from [bundle]. A font that cannot be read (the server went
  /// away right after the start) leaves its text in the regular font.
  static Future<void> load([AssetBundle? bundle]) async {
    final from = bundle ?? rootBundle;
    await Future.wait([
      for (final MapEntry(key: family, value: paths) in files.entries)
        for (final path in paths) _font(from, family, path),
    ]);
  }

  static Future<void> _font(
    AssetBundle bundle,
    String family,
    String path,
  ) async {
    try {
      final bytes = await bundle.load(path);
      await (FontLoader(family)..addFont(Future.value(bytes))).load();
    } on Object {
      // The regular font stays; the next start asks again.
    }
  }
}
