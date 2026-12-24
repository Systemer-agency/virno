// Tests of the fonts that load after the first frame (`LateFonts`): they are
// assets of the client but not fonts of the start, and a font that does not
// come is no error.
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/theme/late_fonts.dart';

/// A bundle of the files in the working folder; [broken] files do not load.
class _Files extends CachingAssetBundle {
  _Files({this.broken = const {}});

  final Set<String> broken;
  final asked = <String>[];

  @override
  Future<ByteData> load(String key) async {
    asked.add(key);
    if (broken.contains(key)) throw StateError('no $key');
    return ByteData.sublistView(File(key).readAsBytesSync());
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final all = [for (final paths in LateFonts.files.values) ...paths];

  test('they are assets, and the start does not wait for them', () {
    final pubspec = File('pubspec.yaml').readAsStringSync();
    final start = pubspec.substring(pubspec.indexOf('\n  fonts:\n'));
    for (final path in all) {
      expect(pubspec, contains('\n    - $path\n'), reason: path);
      expect(start, isNot(contains(path)), reason: path);
    }
  });

  test('every file is asked for', () async {
    final bundle = _Files();
    await LateFonts.load(bundle);
    expect(bundle.asked, unorderedEquals(all));
  });

  test('a font that does not come leaves the program running', () async {
    await expectLater(LateFonts.load(_Files(broken: {...all})), completes);
  });
}
