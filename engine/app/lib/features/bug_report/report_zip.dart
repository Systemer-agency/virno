/// A problem report as a ZIP file, for a user without a network connection to
/// send by e-mail. The files are stored uncompressed (a PNG is already
/// compressed, the journal is small), so neither the web nor the desktop needs
/// a compressor.
library;

import 'dart:convert';
import 'dart:typed_data';

/// CRC-32 (IEEE 802.3), as ZIP requires.
int crc32(List<int> bytes) {
  var crc = 0xFFFFFFFF;
  for (final b in bytes) {
    crc = _table[(crc ^ b) & 0xFF] ^ (crc >>> 8);
  }
  return crc ^ 0xFFFFFFFF;
}

final List<int> _table = List<int>.generate(256, (n) {
  var c = n;
  for (var k = 0; k < 8; k++) {
    c = (c & 1) != 0 ? 0xEDB88320 ^ (c >>> 1) : c >>> 1;
  }
  return c;
});

/// A ZIP archive of [files] (name → bytes), «stored» without compression, with
/// names in UTF-8; [time] is the time of every entry (local, as ZIP stores it).
Uint8List zipStored(Map<String, List<int>> files, DateTime time) {
  final out = BytesBuilder(copy: false);
  final central = BytesBuilder(copy: false);
  final dosTime = (time.hour << 11) | (time.minute << 5) | (time.second ~/ 2);
  final dosDate =
      (((time.year - 1980).clamp(0, 127)) << 9) | (time.month << 5) | time.day;
  for (final MapEntry(key: name, value: data) in files.entries) {
    final nameBytes = utf8.encode(name);
    final crc = crc32(data);
    final offset = out.length;
    // Version 2.0, bit 11: the name is UTF-8, method 0: stored.
    void common(ByteData h, int at) {
      h
        ..setUint16(at, 20, Endian.little)
        ..setUint16(at + 2, 0x0800, Endian.little)
        ..setUint16(at + 4, 0, Endian.little)
        ..setUint16(at + 6, dosTime, Endian.little)
        ..setUint16(at + 8, dosDate, Endian.little)
        ..setUint32(at + 10, crc, Endian.little)
        ..setUint32(at + 14, data.length, Endian.little)
        ..setUint32(at + 18, data.length, Endian.little)
        ..setUint16(at + 22, nameBytes.length, Endian.little)
        ..setUint16(at + 24, 0, Endian.little);
    }

    final local = ByteData(30)..setUint32(0, 0x04034b50, Endian.little);
    common(local, 4);
    out
      ..add(local.buffer.asUint8List())
      ..add(nameBytes)
      ..add(data);
    final entry = ByteData(46)
      ..setUint32(0, 0x02014b50, Endian.little)
      ..setUint16(4, 20, Endian.little);
    common(entry, 6);
    entry
      ..setUint16(32, 0, Endian.little)
      ..setUint16(34, 0, Endian.little)
      ..setUint16(36, 0, Endian.little)
      ..setUint32(38, 0, Endian.little)
      ..setUint32(42, offset, Endian.little);
    central
      ..add(entry.buffer.asUint8List())
      ..add(nameBytes);
  }
  final start = out.length;
  final size = central.length;
  out.add(central.takeBytes());
  final end = ByteData(22)
    ..setUint32(0, 0x06054b50, Endian.little)
    ..setUint16(8, files.length, Endian.little)
    ..setUint16(10, files.length, Endian.little)
    ..setUint32(12, size, Endian.little)
    ..setUint32(16, start, Endian.little);
  out.add(end.buffer.asUint8List());
  return out.takeBytes();
}
