import 'dart:io';
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';

import '../../core/ui/open_target.dart';
import '../../core/ui/system_open_io.dart';
import '../../core/ui/temp_folder_io.dart';
import 'attachments_api.dart';

/// Desktop: no viewer of PDF inside the window; the dialog offers the
/// system one ([openWithSystem]).
Widget? pdfFrame(Uint8List bytes, {Key? key}) => null;

/// The dialog's message when there is no [pdfFrame].
const externalPdfNote =
    'Настільна версія показує PDF програмою перегляду системи.';

/// Writes [bytes] to `<id>.<extension>` ([tempFileName]: [name] is only shown)
/// in the attachments' [privateTempFolder] and opens the file with the system's
/// program for it. A program or a script ([isProgramFile]) is neither written
/// nor started. The file is written without execute permission.
Future<String> openWithSystem(
  String id,
  String name,
  Uint8List bytes,
  String mime, {
  Future<bool> Function(String path) launch = openWithDefaultApp,
  Directory? folder,
}) async {
  if (isProgramFile(name)) {
    return '$programFileWarning. Збережіть файл кнопкою «Зберегти»';
  }
  final dir = folder ?? await privateTempFolder('files');
  final file = File(
    '${dir.path}${Platform.pathSeparator}${tempFileName(id, name)}',
  );
  await file.writeAsBytes(bytes, flush: true);
  if (await launch(file.path)) return 'Відкрито «$name»';
  return 'Файл збережено: ${file.path}. Відкрийте його програмою перегляду.';
}

/// Desktop: the window does not accept files from the file manager (Flutter has
/// no drop target without a plugin); «Додати файл» (Ins) chooses them.
class FileDropRegion extends StatelessWidget {
  const FileDropRegion({
    super.key,
    required this.child,
    required this.onFiles,
    this.enabled = true,
    this.onHover,
  });

  final Widget child;
  final ValueChanged<List<PickedFile>> onFiles;
  final bool enabled;

  /// Files are dragged over the region (`true`) or left it (`false`).
  final ValueChanged<bool>? onHover;

  /// Whether files can be dropped on the window.
  static const supported = false;

  @override
  Widget build(BuildContext context) => child;
}
