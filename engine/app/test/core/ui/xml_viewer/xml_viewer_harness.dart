// Harness of the XML viewer (`XmlViewerDialog`): the indented and
// highlighted text, «Копіювати», «Зберегти».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/xml_viewer/xml_viewer.dart';

import '../../../harness_core/harness.dart';

/// The XML viewer (`XmlViewerDialog`): the indented text, «Копіювати».
class XmlViewerDialogHarness extends AppDialogHarness {
  XmlViewerDialogHarness(super.tester, super.root, super.description);

  static const dialogKey = Key('xml-viewer');

  static const kind = HarnessKind<XmlViewerDialogHarness>(
    'перегляд XML',
    _isDialog,
    XmlViewerDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is XmlViewerDialog;

  /// The XML as shown (the plain text of the `SelectableText.rich`).
  String get xml => byKey(
    WidgetHarness.ofType<SelectableText>(),
    const Key('xml-text'),
  ).widgetAs<SelectableText>().textSpan!.toPlainText();

  ButtonHarness get copyButton => button(const Key('xml-copy'));

  /// «Зберегти».
  ButtonHarness get saveButton => button(const Key('xml-save'));

  /// The text of an empty answer («Сервер не повернув XML»).
  bool get isEmpty => !has(WidgetHarness.ofType<SelectableText>());

  Future<void> copy() => copyButton.tap();
}
