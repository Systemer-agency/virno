import 'dart:convert';
import 'dart:typed_data';

import '../json.dart';

/// A rendered print form (`print.document` / `print.report` result).
class PrintedFile {
  const PrintedFile({
    required this.fileName,
    required this.bytes,
    this.contentType = 'application/pdf',
    this.pages = 0,
  });

  factory PrintedFile.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final Uint8List bytes;
    try {
      bytes = base64Decode(r.requireString('base64'));
    } on FormatException {
      throw const FormatException(
        'Сервер повернув пошкоджений вміст друкованої форми (base64)',
      );
    }
    return PrintedFile(
      fileName: r.stringOr('fileName', 'document.pdf'),
      contentType: r.stringOr('contentType', 'application/pdf'),
      pages: r.intOr('pages', 0),
      bytes: bytes,
    );
  }

  /// `Видаткова накладна РН-000012 від 15.03.2026.pdf`.
  final String fileName;
  final String contentType;

  /// Number of pages.
  final int pages;
  final Uint8List bytes;

  /// The content starts with the PDF signature `%PDF`.
  bool get isPdf =>
      bytes.length >= 4 &&
      bytes[0] == 0x25 &&
      bytes[1] == 0x50 &&
      bytes[2] == 0x44 &&
      bytes[3] == 0x46;
}
