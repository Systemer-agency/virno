// The screen run over every catalog of the build: its list of twelve records
// and the card of a record with every field filled and twelve rows in every
// table (screen_run.dart).
import 'package:oblik/core/json.dart';

import '../../support/screen_fixtures.dart';
import 'screen_run.dart';

void main() {
  runScreens([
    for (var i = 0; i < dumpedCatalogTypes.length; i++) ...[
      ScreenCase(
        'catalog:${asJsonMap(dumpedCatalogTypes[i])['code']}',
        '/catalogs/${asJsonMap(dumpedCatalogTypes[i])['code']}',
      ),
      ScreenCase(
        'card:${asJsonMap(dumpedCatalogTypes[i])['code']}',
        '/catalogs/${asJsonMap(dumpedCatalogTypes[i])['code']}/'
            '${sampleItemId(i)}',
        mainTable: mainTableOf(dumpedCatalogTypes[i]),
      ),
    ],
  ], screenRpc);
}
