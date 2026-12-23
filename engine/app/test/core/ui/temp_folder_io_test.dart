import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/temp_folder_io.dart';
import 'package:oblik/features/print/pdf_platform_io.dart';

// Desktop: the temporary files of the client are of its user alone.
void main() {
  test('one folder of its own for a run, open to its owner alone', () async {
    final folder = await privateTempFolder('print');
    addTearDown(() => folder.deleteSync(recursive: true));
    expect((await privateTempFolder('print')).path, folder.path);
    expect(folder.path, isNot(endsWith('chekchek-print')));
    if (!Platform.isWindows) {
      expect(folder.statSync().mode & 0x3f, 0, reason: 'group and others');
    }
    final pdf = await writeTempPdf('Рахунок 1', Uint8List.fromList([1]));
    expect(File(pdf).parent.path, folder.path);
  });

  test('a folder removed while the client runs is made again', () async {
    final first = await privateTempFolder('files');
    first.deleteSync(recursive: true);
    final second = await privateTempFolder('files');
    addTearDown(() => second.deleteSync(recursive: true));
    expect(second.existsSync(), isTrue);
  });
}
