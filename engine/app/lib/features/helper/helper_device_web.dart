import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:web/web.dart' as web;

import '../attachments/attachments_api.dart' show PickedFile;
import 'helper_files.dart';

/// The longest side of a photo the model reads without loss, and the quality it
/// is written with.
const _longestSide = 1600;
const _quality = 0.85;

/// The photo no larger than [_longestSide], as JPEG on white; `null` when the
/// browser cannot read it.
Future<Uint8List?> shrinkPhoto(Uint8List bytes, String mime) async {
  try {
    final picture = await web.window
        .createImageBitmap(
          web.Blob(<JSAny>[bytes.toJS].toJS, web.BlobPropertyBag(type: mime)),
        )
        .toDart;
    final scale = math.min(
      1,
      _longestSide / math.max(picture.width, picture.height),
    );
    final canvas = web.document.createElement('canvas') as web.HTMLCanvasElement
      ..width = (picture.width * scale).round()
      ..height = (picture.height * scale).round();
    (canvas.getContext('2d')! as web.CanvasRenderingContext2D)
      ..fillStyle = 'white'.toJS
      ..fillRect(0, 0, canvas.width, canvas.height)
      ..drawImage(picture, 0, 0, canvas.width, canvas.height);
    picture.close();
    final done = Completer<web.Blob?>();
    canvas.toBlob(
      ((web.Blob? blob) => done.complete(blob)).toJS,
      'image/jpeg',
      _quality.toJS,
    );
    final blob = await done.future;
    if (blob == null) return null;
    return (await blob.arrayBuffer().toDart).toDart.asUint8List();
  } on Object {
    // A picture the browser does not read goes as it is.
    return null;
  }
}

/// Files in the clipboard (a screenshot) pasted while they are [wanted]. Returns
/// what stops the listening.
void Function() listenToPastedFiles({
  required bool Function() wanted,
  required void Function(List<PickedFile>) onFiles,
}) {
  void read(web.ClipboardEvent event) {
    final list = event.clipboardData?.files;
    if (list == null || list.length == 0 || !wanted()) return;
    event.preventDefault();
    unawaited(_filesOf(list).then(onFiles));
  }

  final listener = read.toJS;
  web.document.addEventListener('paste', listener);
  return () => web.document.removeEventListener('paste', listener);
}

Future<List<PickedFile>> _filesOf(web.FileList list) async => [
  for (var i = 0; i < list.length; i++)
    if (list.item(i) case final file?)
      PickedFile(
        file.name,
        (await file.arrayBuffer().toDart).toDart.asUint8List(),
      ),
];

/// Chrome and Safari have it under a name of their own; Firefox has none.
HelperVoice? deviceVoice() {
  for (final name in const ['SpeechRecognition', 'webkitSpeechRecognition']) {
    final type = globalContext.getProperty<JSFunction?>(name.toJS);
    if (type != null) return _BrowserVoice(type);
  }
  return null;
}

class _BrowserVoice implements HelperVoice {
  _BrowserVoice(this._type);

  final JSFunction _type;
  web.SpeechRecognition? _running;

  @override
  void start({
    required void Function(String) onText,
    required void Function(String?) onEnd,
  }) {
    stop();
    String? problem;
    final recognition = _type.callAsConstructor<web.SpeechRecognition>()
      ..lang = 'uk-UA'
      ..continuous = true
      ..interimResults = true;
    recognition
      ..onresult = ((web.SpeechRecognitionEvent event) {
        if (!identical(_running, recognition)) return;
        final said = StringBuffer();
        for (var i = 0; i < event.results.length; i++) {
          said.write(event.results.item(i).item(0).transcript);
        }
        onText(said.toString());
      }).toJS
      ..onerror = ((web.SpeechRecognitionErrorEvent event) {
        problem = switch (event.error) {
          'not-allowed' || 'service-not-allowed' =>
            'Браузер не дає доступу до мікрофона. Дозвольте його в '
                'налаштуваннях сайту',
          'audio-capture' => 'Мікрофона не знайдено',
          'network' => 'Немає зв\'язку зі службою розпізнавання мовлення',
          // Silence, or stopped by the person.
          _ => null,
        };
      }).toJS
      ..onend = ((web.Event _) {
        if (identical(_running, recognition)) _running = null;
        onEnd(problem);
      }).toJS;
    _running = recognition;
    recognition.start();
  }

  @override
  void stop() => _running?.stop();
}
