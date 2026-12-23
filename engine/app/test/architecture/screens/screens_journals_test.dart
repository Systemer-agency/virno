// The screen run over the journal of every document type of the build: twelve
// documents of the worst case (screen_run.dart).
import 'package:oblik/core/json.dart';

import '../../support/screen_fixtures.dart';
import 'screen_run.dart';

void main() {
  runScreens([
    for (final t in dumpedDocumentTypes)
      ScreenCase(
        'journal:${asJsonMap(t)['code']}',
        '/documents?type=${asJsonMap(t)['code']}',
      ),
  ], screenRpc);
}
