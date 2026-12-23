// The logo outline is the SVG file of the brand identity: the client's
// `assets/brand/logo.svg`. The files `assets/brand/*.svg` are copies of the
// identity files; a release test outside the program keeps them in step with
// their source. This test reads the paths from the files and compares them,
// segment by segment, with the outlines the client paints.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

const _assets = 'assets/brand';

/// The `d` of each path of [file], in order.
List<String> _paths(String file) => [
  for (final m in RegExp(
    r'<path [^>]*?d="([^"]*)"',
  ).allMatches(File(file).readAsStringSync()))
    m[1]!,
];

String _viewBox(String file) =>
    RegExp(r'viewBox="([^"]*)"').firstMatch(File(file).readAsStringSync())![1]!;

/// Converts the [d] of an SVG path to the form of [BrandOutlines]: absolute
/// segments, dropping a move that draws nothing (`z m0 0` at the end of a
/// contour).
List<double> _outlineOf(String d) {
  final tokens = [
    for (final m in RegExp(r'[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)').allMatches(d))
      m[0]!,
  ];
  final segments = <List<double>>[];
  var i = 0;
  var x = 0.0, y = 0.0, startX = 0.0, startY = 0.0;
  String? command;
  double next() => double.parse(tokens[i++]);
  while (i < tokens.length) {
    if (RegExp(r'^[A-Za-z]$').hasMatch(tokens[i])) command = tokens[i++];
    final c = command!;
    final rel = c == c.toLowerCase();
    final ox = rel ? x : 0.0, oy = rel ? y : 0.0;
    switch (c.toUpperCase()) {
      case 'M':
        x = ox + next();
        y = oy + next();
        segments.add([BrandOutlines.move, x, y]);
        (startX, startY) = (x, y);
        command = rel ? 'l' : 'L';
      case 'L':
        x = ox + next();
        y = oy + next();
        segments.add([BrandOutlines.line, x, y]);
      case 'C':
        final a = [ox + next(), oy + next(), ox + next(), oy + next()];
        x = ox + next();
        y = oy + next();
        segments.add([BrandOutlines.cubic, ...a, x, y]);
      case 'Z':
        segments.add([BrandOutlines.close]);
        (x, y) = (startX, startY);
      default:
        throw FormatException('a command the marks do not use: $c', d);
    }
  }
  return [
    for (final (k, s) in segments.indexed)
      if (s.first != BrandOutlines.move ||
          (k + 1 < segments.length &&
              segments[k + 1].first != BrandOutlines.move &&
              segments[k + 1].first != BrandOutlines.close))
        ...s,
  ];
}

/// [actual] is [expected] to a thousandth.
void _same(List<double> actual, List<double> expected, String what) {
  expect(actual, hasLength(expected.length), reason: what);
  for (var i = 0; i < expected.length; i++) {
    expect(actual[i], closeTo(expected[i], 0.001), reason: '$what [$i]');
  }
}

void main() {
  test('the logo is logo.svg', () {
    final paths = _paths('$_assets/logo.svg');
    expect(paths, hasLength(1));
    _same(BrandOutlines.logo, _outlineOf(paths.single), 'logo');
    expect(_viewBox('$_assets/logo.svg'), '0 0 437.1 300');
    expect(BrandOutlines.logoSize, const Size(437.1, 300));
  });

  test('the logo in one line is logo-h.svg', () {
    final paths = _paths('$_assets/logo-h.svg');
    expect(paths, hasLength(1));
    _same(BrandOutlines.logoLine, _outlineOf(paths.single), 'logo-h');
    expect(_viewBox('$_assets/logo-h.svg'), '0 0 970.7 151.5');
    expect(BrandOutlines.logoLineSize, const Size(970.7, 151.5));
  });

  test('the outline fills its view box', () {
    final logo = BrandOutlines.pathOf(BrandOutlines.logo).getBounds();
    expect(logo.left, closeTo(0, 0.5));
    expect(logo.top, closeTo(0, 0.5));
    expect(logo.right, closeTo(437.1, 0.5));
    expect(logo.bottom, closeTo(300, 0.5));
  });
}
