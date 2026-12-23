// The XML viewer of the regulatory forms (the declarations, a tax invoice
// for the ЄРПН): the XML re-indented and highlighted, read-only, with
// «Копіювати» and «Зберегти»; an empty answer of the server says so.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/xml_viewer/xml_viewer.dart';

import '../../../harness_core/harness.dart';
import '../../theme/theme_contrast.dart';
import '../../../support/dialog_host.dart';
import 'xml_viewer_harness.dart';

const _xml =
    '<?xml version="1.0" encoding="windows-1251"?><DECLAR><DECLARBODY>'
    '<R01G7>10000.00</R01G7></DECLARBODY></DECLAR>';

Future<XmlViewerDialogHarness> _open(
  WidgetTester tester, {
  String xml = _xml,
  String? note,
}) async {
  await openDialog<void>(
    tester,
    (c) => showXmlViewer(
      c,
      title: 'Декларація з ПДВ — XML',
      xml: xml,
      fileName: 'J0200126.xml',
      note: note,
    ),
  );
  return ScreenHarness(tester).first(XmlViewerDialogHarness.kind);
}

void main() {
  group('prettyXml', () {
    test('indents nested elements and keeps text elements on one line', () {
      const xml =
          '<?xml version="1.0"?><DECLAR><HEAD><C_DOC>J02</C_DOC></HEAD>'
          '<BODY><R01G7>10000.00</R01G7><EMPTY/></BODY></DECLAR>';
      expect(
        prettyXml(xml),
        '<?xml version="1.0"?>\n'
        '<DECLAR>\n'
        '  <HEAD>\n'
        '    <C_DOC>J02</C_DOC>\n'
        '  </HEAD>\n'
        '  <BODY>\n'
        '    <R01G7>10000.00</R01G7>\n'
        '    <EMPTY/>\n'
        '  </BODY>\n'
        '</DECLAR>',
      );
    });

    test('is idempotent and keeps comments and attributes', () {
      const xml =
          '<!-- демо-формат --><DECLAR xmlns:xsi="x"><R1 a="1">Текст</R1>'
          '</DECLAR>';
      final once = prettyXml(xml);
      expect(prettyXml(once), once);
      expect(once, contains('<!-- демо-формат -->'));
      expect(once, contains('  <R1 a="1">Текст</R1>'));
    });

    test('tolerates unbalanced closing tags', () {
      expect(prettyXml('</A><B/>'), '</A>\n<B/>');
    });
  });

  group('highlightXml', () {
    // A comment, a tag, an attribute and its value, text: every colour of
    // the highlight is text, so it reads on the box of the viewer
    // (`surfaceContainerLow`) at WCAG AA in every theme, the dark one too.
    test('every colour reads on the viewer in every theme', () {
      const xml = '<!-- демо --><R1 a="1">Текст</R1>';
      for (final v in AppThemeVariant.values) {
        final scheme = AppTheme.of(v).colorScheme;
        final box = scheme.surfaceContainerLow;
        for (final span in highlightXml(xml, scheme)) {
          final colour = span.style?.color ?? scheme.onSurface;
          expect(
            contrast(colour, box),
            greaterThanOrEqualTo(textContrast),
            reason:
                '«${v.label}»: «${span.text}» ${hex(colour)} на ${hex(box)}',
          );
        }
      }
    });
  });

  testWidgets('the XML is shown indented; «Копіювати» puts it in the '
      'clipboard', (tester) async {
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add((call.arguments as Map)['text'] as String);
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    final viewer = await _open(tester, note: 'Демо-формат для перевірки');
    expect(viewer.title, 'Декларація з ПДВ — XML');
    expect(viewer, showsText('Демо-формат для перевірки'));
    expect(viewer.xml, prettyXml(_xml));
    expect(viewer.xml, contains('\n    <R01G7>10000.00</R01G7>\n'));
    expect(viewer.saveButton, isShown);

    await viewer.copy();
    expect(copied.single, viewer.xml);
    expect(viewer.screen, showsText('XML скопійовано в буфер обміну'));
  });

  testWidgets('an empty answer of the server says so', (tester) async {
    final viewer = await _open(tester, xml: '  ');
    expect(viewer.isEmpty, isTrue);
    expect(viewer, showsText('Сервер не повернув XML'));
  });
}
