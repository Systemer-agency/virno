import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// File chosen by the user.
class PickedFile {
  const PickedFile({required this.name, required this.bytes});

  final String name;
  final Uint8List bytes;

  /// `12,4 КБ`.
  String get sizeLabel => fileSizeLabel(bytes.length);
}

/// [n] bytes as `12,4 КБ`.
String fileSizeLabel(int n) {
  if (n < 1024) return '$n Б';
  final kb = n * 10 ~/ 1024;
  if (kb < 10240) return '${kb ~/ 10},${kb % 10} КБ';
  final mb = n * 10 ~/ (1024 * 1024);
  return '${mb ~/ 10},${mb % 10} МБ';
}

/// Opens the platform file dialog (browser file input on web, GTK dialog on
/// Linux). Returns `null` when the user cancels.
typedef StatementPicker = Future<PickedFile?> Function();

Future<PickedFile?> pickStatementFile() async {
  final file = await openFile(
    acceptedTypeGroups: const [
      XTypeGroup(label: 'Виписки клієнт-банку (*.txt)', extensions: ['txt']),
      XTypeGroup(label: 'Усі файли'),
    ],
    confirmButtonText: 'Відкрити',
  );
  if (file == null) return null;
  return PickedFile(name: file.name, bytes: await file.readAsBytes());
}

/// Overridden in tests with an in-memory file.
final statementPickerProvider = Provider<StatementPicker>(
  (ref) => pickStatementFile,
);

/// Larger files are certainly not a daily statement and would only stall
/// the server.
const maxStatementBytes = 10 * 1024 * 1024;

const _signature = '1CClientBankExchange';

/// Checks that [bytes] look like a 1CClientBankExchange file. The signature
/// is ASCII and therefore identical in CP1251 and UTF-8 (with or without
/// BOM). Returns an error message or `null`.
String? validateStatementFile(Uint8List bytes) {
  if (bytes.isEmpty) return 'Файл порожній';
  if (bytes.length > maxStatementBytes) {
    return 'Файл завеликий: виписка має бути не більше 10 МБ';
  }
  var start = 0;
  if (bytes.length >= 3 &&
      bytes[0] == 0xEF &&
      bytes[1] == 0xBB &&
      bytes[2] == 0xBF) {
    start = 3;
  }
  while (start < bytes.length &&
      (bytes[start] == 0x20 ||
          bytes[start] == 0x09 ||
          bytes[start] == 0x0D ||
          bytes[start] == 0x0A)) {
    start++;
  }
  final codes = _signature.codeUnits;
  if (bytes.length - start < codes.length) return _notStatement;
  for (var i = 0; i < codes.length; i++) {
    if (bytes[start + i] != codes[i]) return _notStatement;
  }
  return null;
}

const _notStatement =
    'Це не виписка у форматі 1CClientBankExchange: файл має починатися '
    'з рядка «1CClientBankExchange». Вивантажте виписку з клієнт-банку '
    'у форматі «1С: Підприємство».';
