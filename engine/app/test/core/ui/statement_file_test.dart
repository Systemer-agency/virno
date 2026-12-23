// The file of a statement from a client bank (`core/ui/statement_file.dart`):
// the check of the 1CClientBankExchange signature and the size label of a
// picked file.
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/statement_file.dart';

Uint8List bytes(List<int> b) => Uint8List.fromList(b);

void main() {
  group('validateStatementFile', () {
    final signature = ascii.encode(
      '1CClientBankExchange\r\nВерсия'.substring(0, 20),
    );

    test('accepts UTF-8, UTF-8 with BOM and CP1251 files', () {
      expect(
        validateStatementFile(
          bytes(utf8.encode('1CClientBankExchange\r\nВерсияФормата=1.03')),
        ),
        isNull,
      );
      expect(
        validateStatementFile(bytes([0xEF, 0xBB, 0xBF, ...signature])),
        isNull,
      );
      // «Кодировка» in CP1251 after the ASCII signature.
      expect(
        validateStatementFile(
          bytes([...signature, 0x0D, 0x0A, 0xCA, 0xEE, 0xE4, 0xE8]),
        ),
        isNull,
      );
      // Leading blank lines are tolerated.
      expect(
        validateStatementFile(bytes([0x0D, 0x0A, 0x20, ...signature])),
        isNull,
      );
    });

    test('rejects empty, foreign and oversized files', () {
      expect(validateStatementFile(bytes([])), 'Файл порожній');
      expect(
        validateStatementFile(bytes(utf8.encode('1CClient'))),
        contains('1CClientBankExchange'),
      );
      expect(
        validateStatementFile(bytes(utf8.encode('<?xml version="1.0"?>'))),
        contains('Це не виписка'),
      );
      expect(
        validateStatementFile(
          Uint8List(maxStatementBytes + 1)..setAll(0, signature),
        ),
        contains('завеликий'),
      );
      expect(
        validateStatementFile(
          Uint8List(maxStatementBytes)..setAll(0, signature),
        ),
        isNull,
      );
    });

    test('size labels', () {
      PickedFile f(int n) => PickedFile(name: 'f', bytes: Uint8List(n));
      expect(f(512).sizeLabel, '512 Б');
      // 12 700 / 1024 = 12.40 → 12,4 КБ.
      expect(f(12700).sizeLabel, '12,4 КБ');
      // 3 × 1024 × 1024 + 512 × 1024 = 3.5 МБ.
      expect(f(3 * 1024 * 1024 + 512 * 1024).sizeLabel, '3,5 МБ');
    });
  });
}
