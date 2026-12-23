import 'dart:convert';
import 'dart:io';

import 'open_target.dart';

/// Writes [content] (UTF-8 with BOM so spreadsheet apps detect the encoding)
/// to the Downloads folder and returns a message with the full path.
Future<String> saveTextFile(
  String fileName,
  String content, {
  String mimeType = 'text/csv',
}) async {
  final dir = _targetDirectory();
  final file = uniqueFile(dir, fileName);
  await file.writeAsBytes([
    0xEF,
    0xBB,
    0xBF,
    ...utf8.encode(content),
  ], flush: true);
  return 'Файл збережено: ${file.path}';
}

/// Writes [bytes] unchanged (such as a DPS XML file in windows-1251 or a ZIP
/// package) to the Downloads folder and returns a message with the full path.
Future<String> saveBytesFile(
  String fileName,
  List<int> bytes, {
  String mimeType = 'application/octet-stream',
}) async {
  final file = uniqueFile(_targetDirectory(), fileName);
  await file.writeAsBytes(bytes, flush: true);
  return 'Файл збережено: ${file.path}';
}

Directory _targetDirectory() {
  final env = Platform.environment;
  final xdg = env['XDG_DOWNLOAD_DIR'];
  final home = env['HOME'] ?? env['USERPROFILE'];
  for (final candidate in [
    ?xdg,
    if (home != null) '$home${Platform.pathSeparator}Downloads',
    if (home != null) '$home${Platform.pathSeparator}Завантаження',
    ?home,
  ]) {
    final d = Directory(candidate);
    if (d.existsSync()) return d;
  }
  return Directory.current;
}

/// A file of [dir] that does not exist yet, named by [name] made safe
/// ([safeSaveName]).
File uniqueFile(Directory dir, String name) {
  final fileName = safeSaveName(name);
  final sep = Platform.pathSeparator;
  final dot = fileName.lastIndexOf('.');
  final stem = dot > 0 ? fileName.substring(0, dot) : fileName;
  final ext = dot > 0 ? fileName.substring(dot) : '';
  var file = File('${dir.path}$sep$fileName');
  for (var i = 1; file.existsSync(); i++) {
    file = File('${dir.path}$sep$stem ($i)$ext');
  }
  return file;
}
