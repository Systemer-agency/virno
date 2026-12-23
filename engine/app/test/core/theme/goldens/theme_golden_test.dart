// Golden images of the key screens in every theme of the registry: the six
// screens of the theme tests on 1280×700, drawn with the real fonts of the
// client (Liberation Sans, the Material icons), compared to
// `<theme>/<screen>.png` beside this file.
//
// Pixels depend on the platform's text and shadow rendering, so the images are
// made and compared on Linux only (the development machine, the `app-test`
// target of `make`); elsewhere the test is skipped. The guard against a broken
// layout is the layout test (`theme_layout_test.dart`); this one shows what a
// theme looks like and catches a colour or a line changed by accident.
//
// After a deliberate change of the look, a new theme or a Flutter update that
// moves pixels, run `flutter test --update-goldens --tags theme-golden` and
// make its own commit that says what changed on which image.
@Tags(['theme-golden'])
library;

import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/theme/theme_variant.dart';

import '../../../harness_core/harness.dart';
import '../theme_screens.dart';

const _window = Size(1280, 700);

final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

/// Loads every font of the client's font manifest (Liberation Sans and the
/// Material icons) instead of the square glyphs of the test font.
Future<void> _loadAppFonts() async {
  final manifest =
      jsonDecode(await rootBundle.loadString('FontManifest.json')) as List;
  for (final family in manifest.cast<Map<String, Object?>>()) {
    final loader = FontLoader(family['family']! as String);
    for (final font
        in (family['fonts']! as List).cast<Map<String, Object?>>()) {
      loader.addFont(rootBundle.load(font['asset']! as String));
    }
    await loader.load();
  }
}

void main() {
  // Golden images are made on Linux only.
  final skip = !Platform.isLinux;

  setUpAll(_loadAppFonts);

  for (final variant in AppThemeVariant.values) {
    group('«${variant.label}»', () {
      for (final screen in themeScreens) {
        // As on the desktop the client runs on: no touch handles of a
        // text selection (a test runs as Android by default).
        testWidgets(screen.name, skip: skip, variant: _desktop, (tester) async {
          // The chosen theme itself, not only its `ThemeData`: the switch
          // of the interface settings shows it chosen and describes it.
          final app = await screen.open(tester, _window, [
            themeVariantProvider.overrideWith(() => _Chosen(variant)),
          ]);
          await expectLater(
            app.screen.image,
            matchesGoldenFile('${variant.name}/${screen.id}.png'),
          );
        });
      }
    });
  }
}

/// The theme [variant], regardless of what the store of the test says.
class _Chosen extends ThemeVariantNotifier {
  _Chosen(this.variant);

  final AppThemeVariant variant;

  @override
  AppThemeVariant build() => variant;
}
