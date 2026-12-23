import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/file_saver_io.dart';

import 'open_target_test.dart' show hostileNames;

// Desktop: a file is saved in the downloads folder, whatever its name says.
void main() {
  late Directory folder;

  setUp(() => folder = Directory.systemTemp.createTempSync('oblik-save-test'));
  tearDown(() => folder.deleteSync(recursive: true));

  test('a file never leaves its folder', () {
    for (final name in [...hostileNames, '../x.txt', '../../x.sh', '/x']) {
      final file = uniqueFile(folder, name)..writeAsStringSync('x');
      expect(file.parent.path, folder.path, reason: name);
      expect(
        file.resolveSymbolicLinksSync(),
        startsWith(folder.resolveSymbolicLinksSync()),
        reason: name,
      );
    }
  });

  test('a second file of the same name gets a number', () {
    uniqueFile(folder, 'Акт.pdf').writeAsStringSync('1');
    expect(uniqueFile(folder, 'Акт.pdf').path, endsWith('Акт (1).pdf'));
  });
}
