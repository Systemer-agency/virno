// The outlines of the logo are the SVG file `assets/brand/logo.svg`
// (`tool/brand_marks.py`). This test reads the two paths from the file, the
// letters and the check mark, and compares them, segment by segment, with the
// outlines the client paints.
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

/// The box of the drawn [outline], point by point along it: `Path.getBounds`
/// counts the handles of the curves as well.
Rect _drawn(List<double> outline) {
  Rect? box;
  for (final contour in BrandOutlines.pathOf(outline).computeMetrics()) {
    for (var at = 0.0; at <= contour.length; at += 0.25) {
      final p = contour.getTangentForOffset(at)!.position;
      final dot = Rect.fromPoints(p, p);
      box = box?.expandToInclude(dot) ?? dot;
    }
  }
  return box!;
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
    expect(paths, hasLength(2));
    _same(BrandOutlines.letters, _outlineOf(paths.first), 'letters');
    _same(BrandOutlines.tick, _outlineOf(paths.last), 'tick');
    expect(_viewBox('$_assets/logo.svg'), '0 0 565.5 150');
    expect(BrandOutlines.logoSize, const Size(565.5, 150));
  });

  test('the check mark of small sizes is check.svg', () {
    final paths = _paths('$_assets/check.svg');
    expect(paths, hasLength(1));
    _same(BrandOutlines.small, _outlineOf(paths.single), 'small');
    const size = BrandOutlines.smallSize;
    expect(
      _viewBox('$_assets/check.svg'),
      '0 0 ${size.width} ${size.height.toInt()}',
    );
    final mark = _drawn(BrandOutlines.small);
    expect(mark.left, closeTo(0, 0.5));
    expect(mark.top, closeTo(0, 0.5));
    expect(mark.right, closeTo(size.width, 0.5));
    expect(mark.bottom, closeTo(size.height, 0.5));
  });

  test('the outlines fill the view box: the check mark at the left, on the '
      'line of the letters and rising above them', () {
    final letters = _drawn(BrandOutlines.letters);
    final tick = _drawn(BrandOutlines.tick);
    final logo = letters.expandToInclude(tick);
    expect(logo.left, closeTo(0, 0.5));
    expect(logo.top, closeTo(0, 0.5));
    expect(logo.right, closeTo(BrandOutlines.logoSize.width, 0.5));
    expect(logo.bottom, closeTo(BrandOutlines.logoSize.height, 0.5));
    // Its end reaches over the first letter without touching it.
    expect(tick.left, lessThan(letters.left));
    expect(tick.right, greaterThan(letters.left));
    const box = BrandOutlines.tickBox;
    expect(box.left, closeTo(tick.left, 0.5));
    expect(box.top, closeTo(tick.top, 0.5));
    expect(box.right, closeTo(tick.right, 0.5));
    expect(box.bottom, closeTo(tick.bottom, 0.5));
    expect(letters.top - tick.top, greaterThan(20));
    expect(tick.bottom, closeTo(letters.bottom, 5));
  });
}
