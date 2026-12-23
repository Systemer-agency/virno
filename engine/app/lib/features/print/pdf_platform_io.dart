import 'dart:io';
import 'dart:typed_data';

import '../../core/api/ledger_api.dart';
import '../../core/ui/open_target.dart';
import '../../core/ui/system_open_io.dart';
import '../../core/ui/temp_folder_io.dart';
import 'pdf_opener.dart';

/// Desktop: a temporary file opened in the system viewer. The PDF comes over
/// RPC with the session's `Authorization` header, as on the web.
PdfOpener platformPdfOpener({required LedgerApi api}) =>
    FilePdfOpener(api: api, writeFile: writeTempPdf, launch: launchViewer);

/// Writes [bytes] to the [privateTempFolder] of the print forms, under the name
/// from [safePrintFileName]. A file of the same name (the same document printed
/// again) is replaced, so a viewer that has it open shows the new version.
Future<String> writeTempPdf(String fileName, Uint8List bytes) async {
  final dir = await privateTempFolder('print');
  final file = File(
    '${dir.path}${Platform.pathSeparator}${safePrintFileName(fileName)}',
  );
  await file.writeAsBytes(bytes, flush: true);
  return file.path;
}

/// Opens [path] with the desktop's default PDF viewer.
Future<bool> launchViewer(String path) => openWithDefaultApp(path);
