import 'dart:io';

import '../storage/artifact_store.dart';
import '../storage/file_key_value_store_io.dart';
import '../storage/key_value_store.dart';
import 'portable.dart';

/// The portable mode of this executable (`portable.dart`).
PortableLookup findPortable() => findPortableNextTo(
  Platform.resolvedExecutable,
  windows: Platform.isWindows,
);

/// The portable mode of the executable [executable]: its
/// [portableConfigFile], read.
PortableLookup findPortableNextTo(String executable, {required bool windows}) {
  final folder = parentFolder(executable, windows: windows);
  final file = File('$folder${windows ? r'\' : '/'}$portableConfigFile');
  final List<int> bytes;
  try {
    bytes = file.readAsBytesSync();
  } on PathNotFoundException {
    return const NotPortable();
  } on FileSystemException catch (e) {
    return PortableBroken(
      'Файл портативного режиму ${file.path} не прочитано: ${e.message}',
    );
  }
  return portableIn(folder, bytes, windows: windows);
}

/// The window's stores in a portable copy: the settings and the server
/// artifacts in `client/` inside its data folder.
Future<(KeyValueStore, ArtifactStore)> openPortableStores(
  Portable portable,
) async => (
  await FileKeyValueStore.open(File(portable.clientFile('preferences.json'))),
  FileArtifactStore(File(portable.clientFile('artifacts.json'))),
);
