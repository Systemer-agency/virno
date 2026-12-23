/// Desktop: the folder for the temporary files that the client hands to system
/// programs, such as a print form for the PDF viewer or an attachment for its
/// program. The shared temporary folder (`/tmp` on Linux) is accessible to
/// every user of the computer, while these files hold accounting data. So there
/// is one folder with an unpredictable name, open to its owner alone, created
/// once while the client runs.
library;

import 'dart:io';

final _folders = <String, Future<Directory>>{};

/// This run's folder for the files of [kind] (`print`, `files`).
Future<Directory> privateTempFolder(String kind) async {
  final made = _folders[kind] ??= _make(kind);
  try {
    final folder = await made;
    // Cleaned by the system while the client runs.
    if (folder.existsSync()) return folder;
  } on FileSystemException {
    // Tried again below, and its error is the answer.
  }
  return _folders[kind] = _make(kind);
}

/// Creates a folder with a random name. `createTemp` gives it the default
/// permissions, which let other users of the computer read it; on Windows the
/// temporary folder already belongs to the user alone.
Future<Directory> _make(String kind) async {
  final folder = await Directory.systemTemp.createTemp('chekchek-$kind-');
  if (Platform.isWindows) return folder;
  final closed = await Process.run('chmod', ['700', folder.path]);
  if (closed.exitCode != 0) {
    await folder.delete();
    throw FileSystemException('chmod 700: ${closed.stderr}', folder.path);
  }
  return folder;
}
