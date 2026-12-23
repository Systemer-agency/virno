// The screen run over the form of every document type of the build
// (`meta.documentTypes`, test/support/meta/document_types.json): a posted
// document of the worst case, with every field filled, twelve rows in every
// table part and amounts in tens of millions (screen_run.dart).
import 'package:oblik/core/json.dart';

import '../../support/screen_fixtures.dart';
import 'screen_run.dart';

void main() {
  runScreens([
    for (var i = 0; i < dumpedDocumentTypes.length; i++)
      ScreenCase(
        'document:${asJsonMap(dumpedDocumentTypes[i])['code']}',
        '/documents/${sampleDocumentId(i)}',
        mainTable: mainTableOf(dumpedDocumentTypes[i]),
      ),
  ], screenRpc);
}
