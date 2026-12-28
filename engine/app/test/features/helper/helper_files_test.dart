// What may go beside a question: the kinds of file, how many and how large.
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/attachments/attachments_api.dart'
    show PickedFile;
import 'package:oblik/features/helper/helper_files.dart';

Uint8List _bytes(List<int> head, [int size = 0]) =>
    Uint8List(size < head.length ? head.length : size)
      ..setRange(0, head.length, head);

final _jpeg = [0xFF, 0xD8, 0xFF];
final _pdf = ascii.encode('%PDF-1.7');

Future<Uint8List?> _never(Uint8List bytes, String mime) async => null;

void main() {
  test('the kind is told by the first bytes, not by the name', () {
    expect(HelperFiles.kindOf(_bytes(_jpeg)), 'image/jpeg');
    expect(HelperFiles.kindOf(_bytes([0x89, 0x50, 0x4E, 0x47])), 'image/png');
    expect(HelperFiles.kindOf(_bytes(ascii.encode('GIF89a'))), 'image/gif');
    expect(
      HelperFiles.kindOf(_bytes(ascii.encode('RIFF0000WEBP'))),
      'image/webp',
    );
    expect(HelperFiles.kindOf(_bytes(_pdf)), 'application/pdf');
    expect(HelperFiles.kindOf(_bytes(ascii.encode('PK'))), isNull);
    expect(HelperFiles.kindOf(Uint8List(0)), isNull);
  });

  test(
    'three files and three megabytes at most; what is refused is named',
    () async {
      final (:files, :problem) = await HelperFiles.add(const [], [
        PickedFile('а.pdf', _bytes(_pdf, 2000000)),
        PickedFile('б.pdf', _bytes(_pdf, 1500000)),
        PickedFile('в.xlsx', _bytes(ascii.encode('PK'))),
        PickedFile('г.pdf', _bytes(_pdf, 100)),
      ], shrink: _never);
      expect([for (final f in files) f.name], ['а.pdf', 'г.pdf']);
      expect(problem, '«б.pdf» завеликий: разом файли мають бути до 3 МБ');

      final more = await HelperFiles.add(files, [
        PickedFile('д.pdf', _bytes(_pdf, 100)),
        PickedFile('е.pdf', _bytes(_pdf, 100)),
      ], shrink: _never);
      expect(more.files, hasLength(HelperFiles.most));
      expect(more.problem, contains('не більше трьох'));
    },
  );

  test(
    'a photo is made smaller, an animation and a PDF are left as they are',
    () async {
      final asked = <String>[];
      final (:files, :problem) = await HelperFiles.add(
        const [],
        [
          PickedFile('фото.jpg', _bytes(_jpeg, 4000000)),
          PickedFile('рух.gif', _bytes(ascii.encode('GIF89a'), 100)),
          PickedFile('${'я' * 300}.pdf', _bytes(_pdf, 100)),
        ],
        shrink: (bytes, mime) async {
          asked.add(mime);
          return _bytes(_jpeg, 500);
        },
      );
      expect(problem, isNull);
      expect(asked, ['image/jpeg']);
      expect([for (final f in files) f.bytes.length], [500, 100, 100]);
      expect(files.last.name.runes, hasLength(200));
      expect(files.first.toJson()['data'], base64Encode(files.first.bytes));
    },
  );
}
