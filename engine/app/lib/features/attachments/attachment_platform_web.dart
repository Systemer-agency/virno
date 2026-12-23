import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:web/web.dart' as web;

import '../../core/ui/file_saver_web.dart';
import '../../core/ui/pwa/app_window.dart';
import 'attachments_api.dart';

/// Web, in a desktop browser: the PDF in a frame of the dialog, shown by the
/// browser's own viewer with pages, zoom, search and printing. A phone or a
/// tablet does not show a whole PDF in a frame ([AppWindow.pdfFrame]), so the
/// dialog offers the device's viewer ([openWithSystem]).
Widget? pdfFrame(Uint8List bytes, {Key? key}) =>
    probeAppWindow().pdfFrame ? _PdfFrame(key: key, bytes: bytes) : null;

/// The dialog's message when there is no [pdfFrame]: on a phone or a tablet.
const externalPdfNote =
    'На телефоні й планшеті PDF показує переглядач пристрою.';

class _PdfFrame extends StatefulWidget {
  const _PdfFrame({super.key, required this.bytes});

  final Uint8List bytes;

  @override
  State<_PdfFrame> createState() => _PdfFrameState();
}

class _PdfFrameState extends State<_PdfFrame> {
  late final String _url = web.URL.createObjectURL(
    web.Blob(
      <JSAny>[widget.bytes.toJS].toJS,
      web.BlobPropertyBag(type: 'application/pdf'),
    ),
  );

  @override
  void dispose() {
    web.URL.revokeObjectURL(_url);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => HtmlElementView.fromTagName(
    tagName: 'iframe',
    onElementCreated: (element) {
      final frame = element as web.HTMLIFrameElement;
      frame
        ..src = _url
        ..title = 'Перегляд PDF';
      frame.style
        ..border = 'none'
        ..width = '100%'
        ..height = '100%';
    },
  );
}

/// Web: opens the file in a new browser tab (which shows PDFs and images and
/// saves the rest) or, in an iOS app window, in the system viewer; on Android a
/// PDF is downloaded, and the message says where ([BrowserFiles.open]).
Future<String> openWithSystem(
  String id,
  String name,
  Uint8List bytes,
  String mime,
) => webFiles.open(name, bytes, mime);

/// Web: accepts files dragged from the file manager and dropped on the region.
/// While the region is on screen, a file dropped elsewhere in the window does
/// nothing (otherwise the browser would leave the program to show it).
class FileDropRegion extends StatefulWidget {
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
  final ValueChanged<bool>? onHover;

  static const supported = true;

  @override
  State<FileDropRegion> createState() => _FileDropRegionState();
}

class _FileDropRegionState extends State<FileDropRegion> {
  late final JSFunction _over = _onOver.toJS;
  late final JSFunction _drop = _onDrop.toJS;
  late final JSFunction _leave = _onLeave.toJS;
  bool _hover = false;

  @override
  void initState() {
    super.initState();
    web.document.addEventListener('dragover', _over);
    web.document.addEventListener('drop', _drop);
    web.document.addEventListener('dragleave', _leave);
  }

  @override
  void dispose() {
    web.document.removeEventListener('dragover', _over);
    web.document.removeEventListener('drop', _drop);
    web.document.removeEventListener('dragleave', _leave);
    super.dispose();
  }

  bool _hasFiles(web.DragEvent e) {
    final types = e.dataTransfer?.types.toDart ?? const <JSString>[];
    return types.any((t) => t.toDart == 'Files');
  }

  bool _inside(web.DragEvent e) {
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.attached || !mounted) return false;
    final origin = box.localToGlobal(Offset.zero);
    return (origin & box.size).contains(
      Offset(e.clientX.toDouble(), e.clientY.toDouble()),
    );
  }

  void _setHover(bool v) {
    if (_hover == v) return;
    _hover = v;
    widget.onHover?.call(v);
  }

  void _onOver(web.DragEvent e) {
    if (!_hasFiles(e)) return;
    e.preventDefault();
    final inside = widget.enabled && _inside(e);
    e.dataTransfer?.dropEffect = inside ? 'copy' : 'none';
    _setHover(inside);
  }

  void _onLeave(web.DragEvent e) {
    if (!_inside(e)) _setHover(false);
  }

  void _onDrop(web.DragEvent e) {
    if (!_hasFiles(e)) return;
    e.preventDefault();
    final inside = widget.enabled && _inside(e);
    _setHover(false);
    if (!inside) return;
    final list = e.dataTransfer?.files;
    if (list == null) return;
    final files = [for (var i = 0; i < list.length; i++) ?list.item(i)];
    unawaited(_read(files));
  }

  Future<void> _read(List<web.File> files) async {
    final out = <PickedFile>[];
    for (final f in files) {
      final buffer = await f.arrayBuffer().toDart;
      out.add(PickedFile(f.name, buffer.toDart.asUint8List()));
    }
    if (mounted && out.isNotEmpty) widget.onFiles(out);
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
