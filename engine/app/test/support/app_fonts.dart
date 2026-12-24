// The program's fonts in a test (pubspec.yaml `fonts:`): Inter Tight for the
// text (`DsFont.text`) with Liberation Sans behind it (`DsFont.fallback`),
// Liberation Mono for `DsFont.mono` and the Material icons. Without them a test draws every glyph as a square of the font size («FlutterTest»),
// so text is twice as wide as the accountant sees it. A check of what a screen
// cuts off (`test/harness_core/clipping.dart`, the run of the screens) has to
// measure the program's text.
import 'package:flutter/services.dart';

/// Loads the fonts of the program once per test file.
Future<void> loadAppFonts() async {
  if (_loaded) return;
  _loaded = true;
  Future<void> family(String name, List<String> files) async {
    final loader = FontLoader(name);
    for (final f in files) {
      loader.addFont(rootBundle.load('assets/fonts/$f'));
    }
    await loader.load();
  }

  await family('Inter Tight', const [
    'InterTight-Regular.ttf',
    'InterTight-Medium.ttf',
    'InterTight-SemiBold.ttf',
    'InterTight-Bold.ttf',
  ]);
  await family('Liberation Sans', const [
    'LiberationSans-Regular.ttf',
    'LiberationSans-Bold.ttf',
    'LiberationSans-Italic.ttf',
    'LiberationSans-BoldItalic.ttf',
  ]);
  await family('monospace', const [
    'LiberationMono-Regular.ttf',
    'LiberationMono-Bold.ttf',
  ]);
  // The glyphs of the icons (`uses-material-design`): without them an icon is
  // drawn in a fallback font taller than its box.
  final icons = FontLoader('MaterialIcons')
    ..addFont(rootBundle.load('fonts/MaterialIcons-Regular.otf'));
  await icons.load();
}

bool _loaded = false;
