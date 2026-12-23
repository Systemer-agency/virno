/// What the client passes to the system to open: an address with an allowed
/// scheme, or a temporary file whose name uses only safe characters. Names a
/// user typed (an attachment, a document number) never reach a command line:
/// [tempFileName] keeps only the id and the extension, and the launcher
/// (`system_open_io.dart`) passes the path without a shell.
library;

/// The schemes an external address may have: a page or a letter. Anything
/// else (`file:`, `javascript:`, a handler of another program) is refused.
const _openableSchemes = {'http', 'https', 'mailto'};

/// Whether [url] may be opened outside the program.
bool isOpenableUrl(String url) {
  final uri = Uri.tryParse(url.trim());
  if (uri == null || !_openableSchemes.contains(uri.scheme.toLowerCase())) {
    return false;
  }
  return uri.scheme.toLowerCase() == 'mailto' || uri.host.isNotEmpty;
}

/// The extension of [name] as used for the temporary file: lower case, only
/// `a-z` and `0-9`, at most 10 characters; empty if there is none.
String fileExtension(String name) {
  final ext = _extension(name);
  return ext.length > 10 ? ext.substring(0, 10) : ext;
}

String _extension(String name) {
  final dot = name.lastIndexOf('.');
  if (dot < 0) return '';
  return name
      .substring(dot + 1)
      .toLowerCase()
      .replaceAll(RegExp('[^a-z0-9]'), '');
}

/// The name of the temporary copy of a file: its [id] (only letters, digits and
/// `-` kept) and the [fileExtension] of [name], so that the system opens it
/// with the usual program (Word, Excel, the PDF viewer).
String tempFileName(String id, String name) {
  final stem = id.replaceAll(RegExp('[^A-Za-z0-9-]'), '');
  final ext = fileExtension(name);
  final base = stem.isEmpty ? 'file' : stem;
  return ext.isEmpty ? base : '$base.$ext';
}

/// Characters the name of a saved file never has: path and stream separators,
/// the characters Windows rejects in a name, control characters and the marks
/// that change the text direction (they can show an extension the file does not
/// have).
final _notOfName = RegExp(
  '[\\\\/:*?"<>|\u0000-\u001f\u007f-\u009f\u200e\u200f\u202a-\u202e\u2066-\u2069]',
);

/// Windows device names, with any extension.
final _device = RegExp(
  r'^(con|prn|aux|nul|com[0-9]|lpt[0-9])(\.|$)',
  caseSensitive: false,
);

/// The name under which a file is saved in the downloads folder: always a
/// single path component, whatever [name] says. An attachment's name comes from
/// the database, and a database may come from anywhere.
String safeSaveName(String name) {
  final clean = name
      .replaceAll(_notOfName, '_')
      .replaceFirst(RegExp(r'^[\s.]+'), '')
      .replaceFirst(RegExp(r'[\s.]+$'), '');
  if (clean.isEmpty) return 'file';
  return _device.hasMatch(clean) ? '_$clean' : clean;
}

/// Extensions of programs and scripts: such a file is not opened from the
/// program, only saved (the rule of mail clients).
const programExtensions = {
  // Windows
  'exe', 'com', 'bat', 'cmd', 'ps1', 'psm1', 'vbs', 'vbe', 'js', 'jse',
  'wsf', 'wsh', 'msi', 'msp', 'scr', 'pif', 'lnk', 'hta', 'cpl', 'jar',
  'reg', 'scf', 'url', 'msc', 'inf', 'sct', 'chm', 'application',
  // Linux and macOS
  'sh', 'command', 'app', 'desktop', 'run', 'appimage', 'pkg',
};

/// Whether [name] is a program or a script by its extension.
bool isProgramFile(String name) => programExtensions.contains(_extension(name));

/// The warning the user sees instead of the program being launched.
const programFileWarning =
    'Цей файл — програма. Відкривайте лише, якщо довіряєте відправнику';

/// The name of a print form on the disk: letters, digits, spaces and
/// `. - _ №` kept, any other character `_`; the `.pdf` extension.
String safePrintFileName(String name) {
  final stem = name
      .replaceFirst(RegExp(r'\.pdf$', caseSensitive: false), '')
      .replaceAll(RegExp(r'[^\p{L}\p{N} ._№-]', unicode: true), '_')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim()
      .replaceFirst(RegExp(r'^[.\-]+'), '')
      .trim();
  return '${stem.isEmpty ? 'print' : stem}.pdf';
}
