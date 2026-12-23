import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../app_dialog/app_dialog.dart';
import '../ds/ds.dart';
import '../error_view/error_view.dart';
import '../file_saver.dart';

final _token = RegExp(
  r'<!--[\s\S]*?-->|<!\[CDATA\[[\s\S]*?\]\]>|<[^>]*>|[^<]+',
);
final _markup = RegExp(r'<!--[\s\S]*?-->|<[^>]*>');
final _attribute = RegExp(r'''([\w:.-]+)(\s*=\s*)("[^"]*"|'[^']*')''');

/// Re-indents [xml] with [indent] per nesting level. Elements that contain
/// only text stay on one line (`<R01G7>1000.00</R01G7>`). Input that already
/// has line breaks between tags is normalised the same way; text content is
/// trimmed but otherwise kept verbatim.
String prettyXml(String xml, {String indent = '  '}) {
  final tokens = [
    for (final m in _token.allMatches(xml))
      if (m[0]!.trim().isNotEmpty) m[0]!.trim(),
  ];
  bool opens(String t) =>
      t.startsWith('<') &&
      !t.startsWith('</') &&
      !t.startsWith('<?') &&
      !t.startsWith('<!') &&
      !t.endsWith('/>');
  final out = StringBuffer();
  var depth = 0;
  for (var i = 0; i < tokens.length; i++) {
    final t = tokens[i];
    if (t.startsWith('</') && depth > 0) depth--;
    if (opens(t) &&
        i + 2 < tokens.length &&
        !tokens[i + 1].startsWith('<') &&
        tokens[i + 2].startsWith('</')) {
      out.writeln('${indent * depth}$t${tokens[i + 1]}${tokens[i + 2]}');
      i += 2;
      continue;
    }
    out.writeln('${indent * depth}$t');
    if (opens(t)) depth++;
  }
  return out.toString().trimRight();
}

/// Syntax-colored spans for an XML text: tags, attribute names and values,
/// comments; text content keeps the default style. Every colour is used for
/// text on the box of the viewer (`surfaceContainerLow`) and passes AA there in
/// every theme.
List<TextSpan> highlightXml(String xml, ColorScheme scheme) {
  final syntax = DsSyntax.of(scheme);
  final tagStyle = TextStyle(color: syntax.name);
  final spans = <TextSpan>[];
  var pos = 0;
  for (final m in _markup.allMatches(xml)) {
    if (m.start > pos) spans.add(TextSpan(text: xml.substring(pos, m.start)));
    final tag = m[0]!;
    if (tag.startsWith('<!--')) {
      spans.add(
        TextSpan(
          text: tag,
          // Text, not a border: `outline` is below AA as text (3,78 : 1 in
          // «chek chek», 4,30 in the dark theme); the italic sets it apart.
          style: TextStyle(
            color: syntax.punctuation,
            fontStyle: FontStyle.italic,
          ),
        ),
      );
    } else {
      var p = 0;
      for (final a in _attribute.allMatches(tag)) {
        if (a.start > p) {
          spans.add(TextSpan(text: tag.substring(p, a.start), style: tagStyle));
        }
        spans
          ..add(
            TextSpan(
              text: a[1],
              style: TextStyle(color: syntax.attribute),
            ),
          )
          ..add(TextSpan(text: a[2], style: tagStyle))
          ..add(
            TextSpan(
              text: a[3],
              style: TextStyle(color: syntax.string),
            ),
          );
        p = a.end;
      }
      spans.add(TextSpan(text: tag.substring(p), style: tagStyle));
    }
    pos = m.end;
  }
  if (pos < xml.length) spans.add(TextSpan(text: xml.substring(pos)));
  return spans;
}

/// Read-only XML viewer with copy and save actions.
Future<void> showXmlViewer(
  BuildContext context, {
  required String title,
  required String xml,
  required String fileName,
  String? note,
}) => showAppDialog<void>(
  context,
  builder: (_) =>
      XmlViewerDialog(title: title, xml: xml, fileName: fileName, note: note),
);

class XmlViewerDialog extends StatelessWidget {
  const XmlViewerDialog({
    super.key,
    required this.title,
    required this.xml,
    required this.fileName,
    this.note,
  });

  final String title;
  final String xml;
  final String fileName;
  final String? note;

  Future<void> _copy(BuildContext context, String text) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (context.mounted) {
      showInfoSnack(context, 'XML скопійовано в буфер обміну');
    }
  }

  Future<void> _save(BuildContext context, String text) async {
    try {
      final message = await saveTextFile(
        fileName,
        text,
        mimeType: 'application/xml',
      );
      if (context.mounted) showInfoSnack(context, message);
    } on Object catch (e) {
      if (context.mounted) showErrorSnack(context, e);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final pretty = prettyXml(xml);
    return AppDialog(
      key: const Key('xml-viewer'),
      title: title,
      size: DialogSize.large,
      closeButton: true,
      dismiss: DialogDismiss.close,
      dividers: false,
      headerActions: [
        TextButton.icon(
          key: const Key('xml-copy'),
          onPressed: () => unawaited(_copy(context, pretty)),
          icon: const Icon(Icons.copy),
          label: const Text('Копіювати'),
        ),
        TextButton.icon(
          key: const Key('xml-save'),
          onPressed: () => unawaited(_save(context, pretty)),
          icon: const Icon(Icons.download),
          label: const Text('Зберегти'),
        ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (note != null) ...[
            Text(note!, style: theme.textTheme.bodySmall),
            const SizedBox(height: DsSpace.md),
          ],
          Expanded(
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: theme.colorScheme.surfaceContainerLow,
                border: Border.all(color: theme.colorScheme.outlineVariant),
                borderRadius: BorderRadius.circular(
                  DsShape.of(context).radiusControl,
                ),
              ),
              child: xml.trim().isEmpty
                  ? const Center(child: Text('Сервер не повернув XML'))
                  : SingleChildScrollView(
                      padding: const EdgeInsets.all(DsSpace.lg),
                      child: SelectableText.rich(
                        key: const Key('xml-text'),
                        TextSpan(
                          style: DsText.mono(context).copyWith(height: 1.4),
                          children: highlightXml(pretty, theme.colorScheme),
                        ),
                        semanticsLabel: pretty,
                      ),
                    ),
            ),
          ),
        ],
      ),
    );
  }
}
