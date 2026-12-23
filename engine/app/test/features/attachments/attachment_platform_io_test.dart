import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/open_target.dart';
import 'package:oblik/features/attachments/attachment_platform_io.dart';

import '../../core/ui/open_target_test.dart' show hostileNames;

// Desktop: an attachment opened by the program of the system is written
// under its id and extension; the name a colleague gave it is only shown.
void main() {
  const id = '0192f000-0000-7000-8000-00000000f001';
  final pdf = Uint8List.fromList('%PDF-1.7\n'.codeUnits);
  late Directory folder;

  setUp(() {
    folder = Directory.systemTemp.createTempSync('oblik-files-test');
  });
  tearDown(() => folder.deleteSync(recursive: true));

  test('the temporary file is <id>.pdf whatever the name', () async {
    for (final name in hostileNames) {
      final launched = <String>[];
      final message = await openWithSystem(
        id,
        name,
        pdf,
        'application/pdf',
        folder: folder,
        launch: (path) async {
          launched.add(path);
          return true;
        },
      );
      expect(launched, ['${folder.path}${Platform.pathSeparator}$id.pdf']);
      expect(File(launched.single).readAsBytesSync(), pdf);
      expect(message, 'Відкрито «$name»');
    }
    expect(folder.listSync().map((f) => f.uri.pathSegments.last), ['$id.pdf']);
  });

  test('a document keeps its extension for its program', () async {
    final launched = <String>[];
    await openWithSystem(
      id,
      'Звіт & план.DOCX',
      pdf,
      'application/octet-stream',
      folder: folder,
      launch: (path) async {
        launched.add(path);
        return true;
      },
    );
    expect(launched.single, endsWith('$id.docx'));
  });

  test('a program is neither written nor started', () async {
    for (final name in ['setup.exe', 'Рахунок.pdf.exe', 'run.bat', 'x.sh']) {
      final launched = <String>[];
      final message = await openWithSystem(
        id,
        name,
        pdf,
        'application/octet-stream',
        folder: folder,
        launch: (path) async {
          launched.add(path);
          return true;
        },
      );
      expect(launched, isEmpty, reason: name);
      expect(message, startsWith(programFileWarning));
    }
    expect(folder.listSync(), isEmpty);
  });

  test('the file is written without the right to execute', () async {
    if (Platform.isWindows) return;
    final launched = <String>[];
    await openWithSystem(
      id,
      'a.pdf',
      pdf,
      'application/pdf',
      folder: folder,
      launch: (path) async {
        launched.add(path);
        return true;
      },
    );
    final mode = File(launched.single).statSync().mode;
    expect(mode & 0x49, 0, reason: 'no x bit: ${mode.toRadixString(8)}');
  });
}
