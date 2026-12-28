import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// The WebAssembly client renders with single-threaded skwasm: the
/// multi-threaded one corrupted its memory and froze the tab after a few
/// openings of a document form (web/flutter_bootstrap.js). It also needs a
/// cross-origin isolated page, and ledgerd says it is not: the support
/// desk is a frame of another origin (`server::web`).
void main() {
  test('the web client forces single-threaded skwasm', () {
    final bootstrap = File('web/flutter_bootstrap.js').readAsStringSync();
    expect(
      RegExp(r'forceSingleThreadedSkwasm\s*:\s*true').hasMatch(bootstrap),
      isTrue,
      reason:
          'web/flutter_bootstrap.js must pass '
          '`config: { forceSingleThreadedSkwasm: true }` to '
          '_flutter.loader.load',
    );
  });

  // Without this, the right mouse button opens the browser's menu together with
  // the program's menu. The startup of the web client turns the browser menu
  // off before the first frame, and the entry point of every edition starts
  // through the same `runOblik`. The test checks the call in the source,
  // because a widget test runs on the VM, where `kIsWeb` is false and the call
  // does nothing (the driver checks it live: no `contextmenu` reaches the
  // browser).
  test('the web client shows no menu of the browser', () {
    final bootstrap = File('lib/bootstrap.dart').readAsStringSync();
    final run = RegExp(r'Future<void> runOblik\([^)]*\)[^{]*\{([\s\S]*?)\n\}')
        .firstMatch(bootstrap);
    expect(run, isNotNull, reason: 'lib/bootstrap.dart must define runOblik');
    final body = run![1]!;
    final call = RegExp(r'await\s+_ownMenusOnly\(\)').firstMatch(body);
    final app = body.indexOf('_start(');
    expect(
      call != null && app > call.start,
      isTrue,
      reason: 'runOblik must await _ownMenusOnly() before it starts the app',
    );
    final own = RegExp(r'Future<void> _ownMenusOnly\(\) async \{([\s\S]*?)\n\}')
        .firstMatch(bootstrap);
    expect(
      own != null &&
          RegExp(r'if \(!kIsWeb\) return;').hasMatch(own[1]!) &&
          RegExp(r'await\s+BrowserContextMenu\.disableContextMenu\(\)')
              .hasMatch(own[1]!),
      isTrue,
      reason:
          '_ownMenusOnly() must call '
          'BrowserContextMenu.disableContextMenu() on the web',
    );
  });

  // Unless clipped, the label of a leaf node of the semantics tree, which is
  // the text of its element, wraps far beyond the node's box: it is invisible,
  // yet a click on it presses the button (on a phone, the copy of the report
  // button over a dialog takes clicks 20–30 px beside it). The browser driver
  // of the sessions checks this live as well.
  test('the text of a leaf node of the semantics stays in its box', () {
    final index = File('web/index.html').readAsStringSync();
    expect(
      RegExp(
        r'flt-semantics:not\(:has\(\*\)\)\s*\{\s*overflow:\s*hidden\s*!important',
      ).hasMatch(index),
      isTrue,
      reason:
          'web/index.html must clip the label text of a leaf semantics '
          'node to the node: `flt-semantics:not(:has(*)) { overflow: hidden '
          '!important; }`',
    );
  });

  // The start screen draws the logo in the page itself, before any file of the
  // client is there: a changed logo would stay the old one there.
  test('the start screen shows the logo of the program', () {
    List<String?> outline(String text) => [
      RegExp(r'viewBox="([^"]*)"').firstMatch(text)?[1],
      for (final m in RegExp(r'<path [^>]*?d="([^"]*)"').allMatches(text)) m[1],
    ];
    final index = File('web/index.html').readAsStringSync();
    final start = RegExp(r'<div id="start"[\s\S]*?</svg>').firstMatch(index);
    expect(start, isNotNull, reason: 'web/index.html has no start screen');
    expect(
      outline(start![0]!),
      outline(File('assets/brand/logo.svg').readAsStringSync()),
      reason: 'run tool/brand_marks.py',
    );
  });

  // The browser is told of the files of the start at once, not one after
  // another. A font renamed in pubspec.yaml would be asked for in vain, and a
  // new one would wait for its turn again.
  test('the page asks for every font of the start', () {
    final index = File('web/index.html').readAsStringSync();
    final pubspec = File('pubspec.yaml').readAsStringSync();
    final declared = [
      for (final m in RegExp(r'- asset: (\S+)').allMatches(pubspec)) m[1]!,
    ];
    expect(declared, isNotEmpty);
    expect(
      [
        for (final m in RegExp(r"'(assets/fonts/\S+)'").allMatches(index))
          m[1]!,
      ],
      unorderedEquals(declared),
      reason: 'web/index.html must preload the fonts of `fonts:` of pubspec',
    );
  });

  // The start screen is drawn by the page: it has to leave when the client
  // draws, and it repeats the logo of the brand.
  test('the start screen shows the logo and leaves at the first frame', () {
    final index = File('web/index.html').readAsStringSync();
    expect(index, contains("addEventListener('flutter-first-frame'"));
    final logo = File('assets/brand/logo.svg').readAsStringSync();
    final outlines = RegExp(' d="([^"]*)"').allMatches(logo);
    expect(outlines, hasLength(2));
    for (final m in outlines) {
      expect(index, contains(m[1]!), reason: 'the logo changed: copy it');
    }
  });
}
