import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/print.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/ui/file_saver.dart';

/// Report [code] with [params] as an XLSX workbook (`print.reportXlsx`, every
/// report). The representations of references (`<name>$`) stay in the client.
/// [rowOrder] holds the index paths of the rows in on-screen order
/// (`screenRowOrder`), so the workbook of a sorted report follows the screen,
/// as its CSV and print do.
Future<PrintedFile> reportXlsx(
  Rpc rpc,
  String code,
  JsonMap params, {
  List<String>? rowOrder,
}) async {
  const method = 'print.reportXlsx';
  final r = asJsonMap(
    await rpc.call(method, {
      'code': code,
      'params': {
        for (final e in params.entries)
          if (!e.key.endsWith(r'$')) e.key: e.value,
      },
      'rowOrder': ?rowOrder,
    }),
    method,
  );
  final reader = JsonReader(r);
  return PrintedFile(
    fileName: reader.stringOr('fileName', '$code.xlsx'),
    contentType: reader.stringOr('contentType', xlsxContentType),
    bytes: base64Decode(reader.requireString('base64')),
  );
}

const xlsxContentType =
    'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';

/// Saves a file the user downloads (XLSX of a report): the browser's
/// download on web, the Downloads folder on desktop. Tests replace it.
typedef BytesSaver = Future<String> Function(
  String fileName,
  List<int> bytes, {
  String mimeType,
});

final bytesSaverProvider = Provider<BytesSaver>((ref) => saveBytesFile);
