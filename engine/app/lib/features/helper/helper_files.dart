import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../attachments/attachments_api.dart' show PickedFile;
import 'helper_device.dart';

/// A picture or a PDF beside a question: the model reads it.
@immutable
final class HelperFile {
  const HelperFile({
    required this.name,
    required this.mime,
    required this.bytes,
  });

  final String name;
  final String mime;
  final Uint8List bytes;

  bool get isPicture => mime.startsWith('image/');

  /// As `helper.reply` takes it.
  JsonMap toJson() => {'name': name, 'data': base64Encode(bytes)};
}

/// What may go beside a question. The server checks the same
/// (`hosting/helper/src/reply.rs`).
abstract final class HelperFiles {
  /// The most files of a question, and their bytes together.
  static const most = 3;
  static const mostBytes = 3000000;

  /// The most bytes of the files of a conversation: every question sends all of
  /// them again.
  static const mostOfConversation = 6000000;

  static const extensions = ['jpg', 'jpeg', 'png', 'webp', 'gif', 'pdf'];
  static const _longestName = 200;

  static int sizeOf(Iterable<HelperFile> files) =>
      files.fold(0, (sum, f) => sum + f.bytes.length);

  /// The kind of a file the model reads, by its first bytes; `null` for any
  /// other.
  static String? kindOf(Uint8List bytes) {
    bool begins(List<int> with_, [int at = 0]) =>
        bytes.length >= at + with_.length &&
        listEquals(bytes.sublist(at, at + with_.length), with_);
    if (begins(const [0xFF, 0xD8, 0xFF])) return 'image/jpeg';
    if (begins(const [0x89, 0x50, 0x4E, 0x47])) return 'image/png';
    if (begins(ascii.encode('GIF8'))) return 'image/gif';
    if (begins(ascii.encode('RIFF')) && begins(ascii.encode('WEBP'), 8)) {
      return 'image/webp';
    }
    if (begins(ascii.encode('%PDF-'))) return 'application/pdf';
    return null;
  }

  /// [had] with [picked], as many as may go, and why the others may not.
  static Future<({List<HelperFile> files, String? problem})> add(
    List<HelperFile> had,
    List<PickedFile> picked, {
    PhotoShrinker shrink = shrinkPhoto,
  }) async {
    final files = [...had];
    String? problem;
    for (final p in picked) {
      if (files.length >= most) {
        problem ??= 'До запитання можна додати не більше трьох файлів';
        break;
      }
      final mime = kindOf(p.bytes);
      if (mime == null) {
        problem ??=
            '«${p.name}» помічник не прочитає. Підходять фото '
            '(JPEG, PNG, WebP, GIF) і PDF';
        continue;
      }
      // An animation would lose its frames, and a small picture its letters.
      final small = mime == 'image/gif' || !mime.startsWith('image/')
          ? null
          : await shrink(p.bytes, mime);
      final bytes = small == null || small.length >= p.bytes.length
          ? p.bytes
          : small;
      if (sizeOf(files) + bytes.length > mostBytes) {
        problem ??= '«${p.name}» завеликий: разом файли мають бути до 3 МБ';
        continue;
      }
      files.add(
        HelperFile(
          name: String.fromCharCodes(p.name.trim().runes.take(_longestName)),
          mime: kindOf(bytes) ?? mime,
          bytes: bytes,
        ),
      );
    }
    return (files: files, problem: problem);
  }
}

/// Makes a photo smaller; `null` where the device cannot, or need not.
typedef PhotoShrinker = Future<Uint8List?> Function(
  Uint8List bytes,
  String mime,
);

/// What the person says aloud, as text.
abstract interface class HelperVoice {
  /// Listens until [stop]. [onText] gets all that was said so far, every time it
  /// changes; [onEnd] comes once, with the reason when it could not listen.
  void start({
    required ValueChanged<String> onText,
    required ValueChanged<String?> onEnd,
  });

  void stop();
}

/// The recognition of speech of the browser; `null` where there is none. Tests
/// give their own.
final helperVoiceProvider = Provider<HelperVoice?>((ref) => deviceVoice());
