// Tests the «Файли» tab of a contract card: the scan of the contract is
// attached with Ins, opened with Enter and marked for deletion with Del after a
// question; a file of the contract shown in a document is changed only in its
// card; a file of a type the server does not take is rejected before it is
// sent.
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/open_target.dart';
import 'package:oblik/features/attachments/attachment_viewer/attachment_viewer.dart';
import 'package:oblik/features/attachments/attachments_api.dart';
import 'package:oblik/features/attachments/attachments_panel/attachments_panel.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/choice_fixtures.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../attachment_viewer/attachment_viewer_harness.dart';
import 'attachments_panel_harness.dart';

/// The contract keeps files, shown in documents «з договору».
final _contractType = <String, Object?>{
  ...contractType,
  'attachments': {'inDocuments': 'з договору'},
};

const _scanId = '0192f000-0000-7000-8000-00000000f001';
const _photoId = '0192f000-0000-7000-8000-00000000f002';
const _ownerContract = '0192f000-0000-7000-8000-00000000c0de';

JsonMap _file(
  String id,
  String name,
  String mime, {
  int size = 610,
  bool marked = false,
  JsonMap? source,
}) => {
  'id': id,
  'ownerKind': 'CATALOG_ITEM',
  'ownerType': 'contract',
  'ownerId': source == null ? contractOfficeSaleId : _ownerContract,
  'name': name,
  'mime': mime,
  'size': size,
  'sizeLabel': '$size Б',
  'sha256': 'ab' * 32,
  'createdAt': '2026-03-15T10:00:00.000Z',
  'createdBy': {'id': '00000000-0000-8000-8000-000000000001', 'name': 'Анна'},
  'deletionMark': marked,
  'source': ?source,
};

/// A 1×1 PNG.
final _png = Uint8List.fromList(
  base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
  ),
);

FakeRpc _rpc(List<JsonMap> files) {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [...catalogTypes, _contractType])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on(
      'choice.links.calculate',
      (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
    )
    ..on(
      'catalog.get',
      (p) => [
        ...counterparties,
        ...choiceCounterparties,
        ...contracts,
      ].firstWhere((c) => c['id'] == p['id']),
    )
    ..on(
      'attachment.list',
      (p) => {
        'owner': {'label': 'Договір: Договір продажу № 2'},
        'items': files,
        'limits': {
          'maxBytes': 20 * 1024 * 1024,
          'maxLabel': '20 МБ',
          'extensions': ['pdf', 'png', 'jpg'],
          'maxFiles': 10,
        },
        'addable': true,
      },
    )
    ..on('attachment.create', (p) {
      final sent = asJsonList(p['files']);
      return {
        'items': [
          for (final f in sent)
            _file(_photoId, asJsonMap(f)['name'] as String, 'image/png'),
        ],
      };
    })
    ..on('attachment.markDeleted', (p) {
      final f = files.firstWhere((f) => f['id'] == p['id']);
      return {...f, 'deletionMark': p['mark']};
    })
    ..on(
      'attachment.get',
      (p) => {
        ...files.firstWhere((f) => f['id'] == p['id']),
        'content': base64Encode(_png),
      },
    );
  return rpc;
}

Future<TestApp> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  List<PickedFile> chosen = const [],
  List<String>? saved,
}) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('contract'),
    overrides: [
      fileChooserProvider.overrideWithValue((_) async => chosen),
      attachmentSaverProvider.overrideWithValue((
        name,
        bytes, {
        String mimeType = '',
      }) async {
        saved?.add(name);
        return 'Файл збережено: $name';
      }),
    ],
  );
  unawaited(
    app.router.push(AppRoutes.catalogItem('contract', contractOfficeSaleId)),
  );
  await tester.pumpAndSettle();
  return app;
}

AttachmentsPanelHarness _panel(TestApp app) =>
    app.harness(AttachmentsPanelHarness.kind);

void main() {
  testWidgets(
    'the contract card lists its files and attaches a scan with Ins',
    (tester) async {
      final rpc = _rpc([_file(_scanId, 'Договір 15.pdf', 'application/pdf')]);
      final app = await _open(
        tester,
        rpc,
        chosen: [PickedFile('Видаткова.png', _png)],
      );
      expect(rpc.lastParams('attachment.list')['owner'], contractOfficeSaleId);
      final panel = _panel(app);
      expect(panel, showsText('Файли (1)'));
      expect(panel.table.rowCount, 1);
      expect(panel.table.columnTexts('Файл'), ['Договір 15.pdf']);
      expect(panel.table.columnTexts('Додав'), ['Анна']);

      await panel.table.insert();
      final sent = rpc.lastParams('attachment.create');
      expect(sent['owner'], contractOfficeSaleId);
      final file = asJsonMap(asJsonList(sent['files']).single);
      expect(file['name'], 'Видаткова.png');
      expect(base64Decode(file['content'] as String), _png);
      expect(app.screen.snack.message, 'Файл «Видаткова.png» прикріплено');
    },
  );

  testWidgets('a file the server does not take is refused before sending', (
    tester,
  ) async {
    final rpc = _rpc(const []);
    final app = await _open(
      tester,
      rpc,
      chosen: [PickedFile('setup.exe', _png)],
    );
    final panel = _panel(app);
    expect(panel.table.rowCount, 0);
    await panel.addButton.tap();
    expect(rpc.count('attachment.create'), 0);
    expect(
      app.screen.snack.message,
      contains('«setup.exe» — такий тип не прикріплюється'),
    );
  });

  testWidgets('Del marks a file after the question; a file of the contract '
      'shown with a document is not marked here', (tester) async {
    final rpc = _rpc([
      _file(_scanId, 'Акт.pdf', 'application/pdf'),
      _file(
        _photoId,
        'Договір 15.pdf',
        'application/pdf',
        source: {
          'field': 'contract',
          'fieldLabel': 'Договір',
          'type': 'contract',
          'id': _ownerContract,
          'name': 'Договір № 15',
          'label': 'з договору',
        },
      ),
    ]);
    final app = await _open(tester, rpc);
    final panel = _panel(app);
    expect(panel.table.columnTexts('Звідки'), ['', 'з договору: Договір № 15']);

    await panel.table.select(0);
    await panel.table.deleteSelected();
    final question = app.screen.confirmDialog;
    expect(
      question.message,
      contains('Позначити файл «Акт.pdf» на вилучення?'),
    );
    await question.confirmButton.tap();
    expect(rpc.lastParams('attachment.markDeleted'), {
      'id': _scanId,
      'mark': true,
    });

    await panel.table.select(1);
    expect(panel.markButton.isEnabled, isFalse);
    expect(panel.markButton.tooltip, contains('у картці договору'));
  });

  testWidgets('Enter opens an image in the program', (tester) async {
    final rpc = _rpc([
      _file(_photoId, 'Видаткова.png', 'image/png', size: _png.length),
    ]);
    final app = await _open(tester, rpc);
    final panel = _panel(app);
    await panel.table.select(0);
    await panel.table.openSelected();
    expect(rpc.lastParams('attachment.get')['id'], _photoId);
    final viewer = app.harness(AttachmentViewerHarness.kind);
    expect(viewer, showsText('Видаткова.png'));
    expect(viewer.showsImage, isTrue);
  });

  testWidgets('a program is not opened, only saved with the warning', (
    tester,
  ) async {
    const exeId = '0192f000-0000-7000-8000-00000000f003';
    final rpc = _rpc([
      _file(exeId, 'Рахунок.pdf.exe', 'application/octet-stream'),
    ]);
    final saved = <String>[];
    final app = await _open(tester, rpc, saved: saved);
    final panel = _panel(app);
    await panel.table.select(0);
    await panel.table.openSelected();
    expect(app.screen.has(AttachmentViewerHarness.kind), isFalse);
    expect(saved, ['Рахунок.pdf.exe']);
    expect(
      app.screen.snack.message,
      '$programFileWarning. Файл збережено: Рахунок.pdf.exe',
    );
  });
}
