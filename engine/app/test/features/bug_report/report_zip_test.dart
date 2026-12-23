// Tests the ZIP of «Зберегти у файл»: CRC-32 as ZIP requires it, entries stored
// uncompressed, readable through the central directory.
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/bug_report/report_zip.dart';

/// The entries of a stored ZIP read back through its central directory.
Map<String, List<int>> _read(Uint8List zip) {
  final d = ByteData.sublistView(zip);
  final end = zip.length - 22;
  expect(d.getUint32(end, Endian.little), 0x06054b50);
  final count = d.getUint16(end + 10, Endian.little);
  var at = d.getUint32(end + 16, Endian.little);
  final out = <String, List<int>>{};
  for (var i = 0; i < count; i++) {
    expect(d.getUint32(at, Endian.little), 0x02014b50);
    final crc = d.getUint32(at + 16, Endian.little);
    final size = d.getUint32(at + 20, Endian.little);
    final nameLength = d.getUint16(at + 28, Endian.little);
    final offset = d.getUint32(at + 42, Endian.little);
    final name = utf8.decode(zip.sublist(at + 46, at + 46 + nameLength));
    expect(d.getUint32(offset, Endian.little), 0x04034b50);
    final data = zip.sublist(
      offset + 30 + nameLength,
      offset + 30 + nameLength + size,
    );
    expect(crc32(data), crc, reason: name);
    out[name] = data;
    at += 46 + nameLength;
  }
  return out;
}

void main() {
  test('CRC-32 of the check value', () {
    expect(crc32(ascii.encode('123456789')), 0xCBF43926);
    expect(crc32(const []), 0);
  });

  test('the entries come back as they were, names in UTF-8', () {
    final png = [0x89, 0x50, 0x4e, 0x47, 0, 255];
    final zip = zipStored({
      'README.txt': utf8.encode('Звіт про проблему'),
      'screenshot.png': png,
    }, DateTime(2026, 12, 22, 10, 15, 30));
    final back = _read(zip);
    expect(back.keys, ['README.txt', 'screenshot.png']);
    expect(utf8.decode(back['README.txt']!), 'Звіт про проблему');
    expect(back['screenshot.png'], png);
    // The time of the entry: 10:15:30, 22.12.2026 in the DOS format.
    final d = ByteData.sublistView(zip);
    expect(d.getUint16(10, Endian.little), (10 << 11) | (15 << 5) | 15);
    expect(d.getUint16(12, Endian.little), (46 << 9) | (12 << 5) | 22);
  });
}
