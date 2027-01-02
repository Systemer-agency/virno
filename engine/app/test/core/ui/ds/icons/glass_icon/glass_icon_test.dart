// `GlassIcon`: the picture of a section or a document. Its drawing is generated out
// of the SVG files of the brand book (`tool/glass_icons.py`), so the files and the
// generated code are compared here.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';
import 'glass_icon_harness.dart';

const _source = '../../docs/brand/icons';
const _generated = 'lib/core/ui/ds/icons/glass_icon/glass_icons.g.dart';

/// The FNV-1a of a file, as `tool/glass_icons.py` writes it.
String _mark(File file) {
  var value = 0x811C9DC5;
  for (final byte in file.readAsBytesSync()) {
    value = ((value ^ byte) * 0x01000193) & 0xFFFFFFFF;
  }
  return value.toRadixString(16).padLeft(8, '0');
}

String _nameOf(File file) => file.uri.pathSegments.last;

/// The colours in which [icon] is drawn, without the empty ground.
Future<Set<int>> _inks(GlassIconData icon) async {
  final recorder = ui.PictureRecorder();
  icon.paint(Canvas(recorder), 32);
  final image = await recorder.endRecording().toImage(32, 32);
  final bytes = await image.toByteData();
  image.dispose();
  return {
    for (var i = 0; i < bytes!.lengthInBytes; i += 4)
      if (bytes.getUint8(i + 3) > 0) bytes.getUint32(i),
  };
}

void main() {
  final files = [
    for (final f in Directory(_source).listSync().whereType<File>())
      if (f.path.endsWith('.svg')) f,
  ]..sort((a, b) => a.path.compareTo(b.path));

  test('the code has every icon of the brand book as it is now', () {
    expect(files, isNotEmpty);
    final marks = [
      for (final line in File(_generated).readAsLinesSync())
        if (line.startsWith('// ') && line.contains('.svg ')) line.substring(3),
    ];
    expect(marks, [
      for (final f in files) '${_nameOf(f)} ${_mark(f)}',
    ], reason: 'python3 tool/glass_icons.py');
    expect(
      [for (final i in GlassIcons.all) '${i.name}.svg'],
      [for (final f in files) _nameOf(f)],
    );
  });

  test(
    'every icon is drawn: a shape and the glass over it, inside its field',
    () async {
      const field = Rect.fromLTWH(
        0,
        0,
        GlassIconData.field,
        GlassIconData.field,
      );
      for (final icon in GlassIcons.all) {
        expect(icon.under, isNotEmpty, reason: icon.name);
        expect(icon.glass, isNotEmpty, reason: icon.name);
        for (final path in [...icon.under, ...icon.glass]) {
          final bounds = path.getBounds();
          expect(
            field.expandToInclude(bounds),
            field,
            reason: '${icon.name}: $bounds',
          );
        }
        expect((await _inks(icon)).length, greaterThan(20), reason: icon.name);
      }
    },
  );

  testWidgets('an icon has the size asked for and leaves nothing for a screen '
      'reader: the name is beside it', (tester) async {
    final screen = await pumpComponent(
      tester,
      Row(
        mainAxisSize: MainAxisSize.min,
        children: [GlassIcon(GlassIcons.sales, size: 34), const Text('Продаж')],
      ),
    );
    final icon = screen.first(GlassIconHarness.kind);
    expect(icon.picture, same(GlassIcons.sales));
    expect(icon.size, const Size.square(34));
    expect(icon.isFaded, isFalse);
    expect(screen.emptySemanticsLeaves, isEmpty);
  });

  testWidgets('a section that is not in use steps back with its picture', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          GlassIcon(GlassIcons.vat, size: 34),
          GlassIcon(GlassIcons.vat, size: 34, faded: true),
        ],
      ),
    );
    final [used, unused] = screen.all(GlassIconHarness.kind);
    expect(used.opacity, 1);
    expect(unused.isFaded, isTrue);
    expect(unused.opacity, lessThan(0.6));
  });
}
