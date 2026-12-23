// The portable mode of the desktop window (engine/docs/help/19-admin.md
// «Портативний режим»): `chekchek.portable.json` next to the executable keeps the
// data of `ledgerd` and the window's settings and artifacts in a folder beside
// it, by the same rules as `server::portable`. A file that cannot be used stops
// startup and says what to do.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/local_backend/local_backend.dart';
import 'package:oblik/core/portable/portable.dart';
import 'package:oblik/core/storage/file_key_value_store_io.dart';

PortableLookup _linux(String? content) => portableIn(
  '/media/stick/chekchek',
  content == null ? null : utf8.encode(content),
  windows: false,
);

String _dataDir(PortableLookup l) => (l as Portable).dataDir;

String _reason(PortableLookup l) => (l as PortableBroken).reason;

void main() {
  group('portableIn', () {
    test('no file: not portable', () {
      expect(_linux(null), isA<NotPortable>());
    });

    test(
      'an empty file or {} — the folder chekchek-data beside the program',
      () {
        for (final content in ['', ' \n', '{}', '\uFEFF{}']) {
          final p = _linux(content) as Portable;
          expect(
            p.dataDir,
            '/media/stick/chekchek/chekchek-data',
            reason: content,
          );
          expect(p.config, '/media/stick/chekchek/chekchek.portable.json');
          expect(
            p.clientFile('preferences.json'),
            '/media/stick/chekchek/chekchek-data/client/preferences.json',
          );
        }
      },
    );

    test('dataDir relative to the folder of the program, or absolute', () {
      expect(
        _dataDir(_linux('{"dataDir": "дані"}')),
        '/media/stick/chekchek/дані',
      );
      expect(
        _dataDir(_linux('{"dataDir": "../chekchek-data"}')),
        '/media/stick/chekchek/../chekchek-data',
      );
      expect(_dataDir(_linux('{"dataDir": " /srv/oblik "}')), '/srv/oblik');
    });

    test('Windows paths read as Windows reads them', () {
      PortableLookup win(String dataDir) => portableIn(
        r'D:\Облік',
        utf8.encode(jsonEncode({'dataDir': dataDir})),
        windows: true,
      );
      expect(_dataDir(win('chekchek-data')), r'D:\Облік\chekchek-data');
      expect(_dataDir(win(r'..\chekchek-data')), r'D:\Облік\..\chekchek-data');
      expect(_dataDir(win(r'E:\дані')), r'E:\дані');
      expect(_dataDir(win('E:/дані')), 'E:/дані');
      expect(_dataDir(win(r'\\nas\share\oblik')), r'\\nas\share\oblik');
      expect(
        (win('x') as Portable).clientFile('artifacts.json'),
        r'D:\Облік\x\client\artifacts.json',
      );
      expect(_reason(win(r'\oblik')), contains('кореня поточного диска'));
      expect(_reason(win('E:oblik')), contains('поточної теки диска'));
    });

    test('what stops the start names the file and what to do', () {
      for (final (content, words) in [
        ('{', 'це не JSON'),
        ('[]', 'не JSON-об\'єкт'),
        ('{"datadir": "x"}', 'невідомий ключ «datadir»'),
        ('{"dataDir": 5}', 'шлях до теки даних — не рядок'),
        ('{"dataDir": "  "}', 'шлях до теки даних порожній'),
        ('{"dataDir": "~/oblik"}', '«~» не розкривається'),
      ]) {
        final reason = _reason(_linux(content));
        expect(reason, contains(words), reason: content);
        expect(
          reason,
          contains('/media/stick/chekchek/chekchek.portable.json'),
        );
        expect(reason, contains('видаліть'));
      }
      // Notepad's «Unicode» is UTF-16
      final utf16 = portableIn('/x', [
        0xFF,
        0xFE,
        0x7B,
        0,
        0x7D,
        0,
      ], windows: false);
      expect(_reason(utf16), contains('UTF-8'));
    });
  });

  group('next to the executable', () {
    late Directory dir;
    setUp(() => dir = Directory.systemTemp.createTempSync('portable'));
    tearDown(() => dir.deleteSync(recursive: true));

    test('the file beside the executable switches the mode on', () {
      final exe = '${dir.path}/oblik';
      expect(findPortableNextTo(exe, windows: false), isA<NotPortable>());
      File('${dir.path}/chekchek.portable.json').writeAsStringSync('');
      expect(
        _dataDir(findPortableNextTo(exe, windows: false)),
        '${dir.path}/chekchek-data',
      );
    });
  });

  group('FileKeyValueStore', () {
    late Directory dir;
    setUp(() => dir = Directory.systemTemp.createTempSync('portable-store'));
    tearDown(() => dir.deleteSync(recursive: true));

    File file() => File('${dir.path}/chekchek-data/client/preferences.json');

    test('keeps the settings for the next start', () async {
      final first = await FileKeyValueStore.open(file());
      expect(first.getString('core.serverUrl'), isNull);
      await first.setString('ui.theme', 'modern');
      await first.setString('session.period', '2026-12');
      await first.remove('session.period');

      final next = await FileKeyValueStore.open(file());
      expect(next.getString('ui.theme'), 'modern');
      expect(next.getString('session.period'), isNull);
    });

    test(
      'a damaged file is an empty store; the next write replaces it',
      () async {
        file()
          ..createSync(recursive: true)
          ..writeAsStringSync('{"ui.theme": ');
        final store = await FileKeyValueStore.open(file());
        expect(store.getString('ui.theme'), isNull);
        await store.setString('ui.theme', 'classic');
        expect(
          (await FileKeyValueStore.open(file())).getString('ui.theme'),
          'classic',
        );
      },
    );
  });

  test('the window passes the data folder of a portable copy to ledgerd', () {
    expect(ledgerdArguments(), ['app', '--no-browser', '--exit-with-stdin']);
    expect(ledgerdArguments(dataDir: '/media/stick/chekchek/chekchek-data'), [
      'app',
      '--no-browser',
      '--exit-with-stdin',
      '--data-dir',
      '/media/stick/chekchek/chekchek-data',
    ]);
  });
}
