// The artifact store kept between sessions: the desktop client's file keeps the
// artifacts with their etags and the metaHash; a damaged file is an empty
// store, not a failed startup.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/storage/artifact_store.dart';

void main() {
  late Directory dir;
  setUp(() => dir = Directory.systemTemp.createTempSync('artifacts'));
  tearDown(() => dir.deleteSync(recursive: true));

  File file() => File('${dir.path}/oblik/artifacts.json');

  test('a file store keeps the artifacts and the metaHash for the next '
      'start', () async {
    final first = FileArtifactStore(file());
    expect(await first.metaHash(), isNull);
    expect(await first.read('meta.model', ''), isNull);
    await first.write(
      'meta.model',
      '',
      etag: 'e1:ab',
      json: {
        'documentTypes': [
          {'code': 'trade.sales_invoice'},
        ],
      },
      metaHash: 'mh-1',
    );

    final next = FileArtifactStore(file());
    expect(await next.metaHash(), 'mh-1');
    final kept = (await next.read('meta.model', ''))!;
    expect(kept.etag, 'e1:ab');
    expect(kept.json, {
      'documentTypes': [
        {'code': 'trade.sales_invoice'},
      ],
    });
    // A write without a known metaHash: the store is of none.
    await next.write('meta.model', '', etag: 'e1:cd', json: 1);
    expect(await FileArtifactStore(file()).metaHash(), isNull);
  });

  test(
    'a damaged file is an empty store; the next write replaces it',
    () async {
      file()
        ..createSync(recursive: true)
        ..writeAsStringSync('{"metaHash": "mh-1", "artifacts": {');
      final store = FileArtifactStore(file());
      expect(await store.metaHash(), isNull);
      expect(await store.read('meta.model', ''), isNull);
      await store.write(
        'meta.model',
        '',
        etag: 'e1:ef',
        json: [],
        metaHash: 'h',
      );
      expect(
        (await FileArtifactStore(file()).read('meta.model', ''))!.etag,
        'e1:ef',
      );
    },
  );

  test('the data folder of the program is the one of ledgerd', () {
    expect(
      artifactsFolder({'XDG_DATA_HOME': '/x', 'HOME': '/h'}, os: 'linux'),
      '/x/chekchek',
    );
    expect(
      artifactsFolder({'HOME': '/h'}, os: 'linux'),
      '/h/.local/share/chekchek',
    );
    expect(
      artifactsFolder({
        'APPDATA': r'C:\Users\u\AppData\Roaming',
        'LOCALAPPDATA': r'C:\Users\u\AppData\Local',
      }, os: 'windows'),
      r'C:\Users\u\AppData\Local\chekchek',
    );
    expect(
      artifactsFolder({'XDG_DATA_HOME': 'data', 'HOME': '/h'}, os: 'linux'),
      '/h/.local/share/chekchek',
    );
    expect(
      artifactsFolder({'HOME': '/h'}, os: 'macos'),
      '/h/Library/Application Support/chekchek',
    );
    expect(artifactsFolder(const {}, os: 'linux'), isNull);
    expect(artifactsFolder({'HOME': '/h'}, os: 'android'), isNull);
  });

  test('the memory store of the tests', () async {
    final store = MemoryArtifactStore();
    await store.write('meta.model', '', etag: 'e', json: 1, metaHash: 'h');
    expect(
      (await store.metaHash(), (await store.read('meta.model', ''))!.etag),
      ('h', 'e'),
    );
    await store.clear();
    expect(await store.read('meta.model', ''), isNull);
  });
}
