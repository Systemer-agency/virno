import 'dart:typed_data';

import '../attachments/attachments_api.dart' show PickedFile;
import 'helper_files.dart';

/// Desktop: the photo goes as it is.
Future<Uint8List?> shrinkPhoto(Uint8List bytes, String mime) async => null;

/// Desktop: files are not pasted. Returns what stops the listening.
void Function() listenToPastedFiles({
  required bool Function() wanted,
  required void Function(List<PickedFile>) onFiles,
}) => () {};

/// Desktop: there is no recognition of speech.
HelperVoice? deviceVoice() => null;
