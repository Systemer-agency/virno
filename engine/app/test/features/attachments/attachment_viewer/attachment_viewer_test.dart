// Tests the viewer of an attached file: the program shows an image itself; on
// the desktop a PDF is offered to the system viewer (the web shows it in a
// frame of the dialog).
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/features/attachments/attachment_viewer/attachment_viewer.dart';
import 'package:oblik/features/attachments/attachments_api.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import 'attachment_viewer_harness.dart';

const _id = '0192f000-0000-7000-8000-00000000f001';

Attachment _file(String name, String mime) => Attachment(
  id: _id,
  ownerId: '0192f000-0000-7000-8000-00000000c0de',
  name: name,
  mime: mime,
  size: 68,
  sizeLabel: '68 Б',
  createdBy: 'Анна',
  createdAt: '2026-03-15T10:00:00.000Z',
);

const _png =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

Future<AttachmentViewerHarness> _pump(
  WidgetTester tester,
  Attachment file,
  String content,
) async {
  final rpc = FakeRpc()
    ..on(
      'attachment.get',
      (_) => {
        'id': file.id,
        'ownerId': file.ownerId,
        'name': file.name,
        'mime': file.mime,
        'size': file.size,
        'content': content,
      },
    );
  await tester.pumpWidget(
    ProviderScope(
      overrides: [rpcProvider.overrideWithValue(rpc)],
      child: MaterialApp(
        home: Scaffold(body: AttachmentViewer(file: file)),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).first(AttachmentViewerHarness.kind);
}

void main() {
  testWidgets('an image is shown in the program, with who added it', (
    tester,
  ) async {
    final viewer = await _pump(
      tester,
      _file('Видаткова.png', 'image/png'),
      _png,
    );
    expect(viewer.showsImage, isTrue);
    expect(viewer, showsText('Видаткова.png'));
    expect(viewer, showsTextContaining('додав Анна'));
    expect(viewer.saveButton.label, 'Зберегти (Ctrl+S)');
  });

  testWidgets('a PDF on the desktop goes to the system viewer', (tester) async {
    final viewer = await _pump(
      tester,
      _file('Договір 15.pdf', 'application/pdf'),
      base64Encode(utf8.encode('%PDF-1.4\n%%EOF\n')),
    );
    expect(viewer.showsImage, isFalse);
    expect(viewer.offersSystemViewer, isTrue);
  });
}
