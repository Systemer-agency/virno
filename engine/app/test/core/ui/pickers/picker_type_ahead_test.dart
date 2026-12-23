// Tests «Жодна набрана літера не губиться»: typing in a reference cell or a
// reference field opens the list under it with that letter, and the letters
// typed right after it go to the search too, both those typed before the editor
// of the cell has the focus (within the frame that opens it) and those typed
// after. Web and desktop select everything in a field that gets the focus, so
// otherwise the next letter would replace the first one.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'pickers_harness.dart';

final _platforms = TargetPlatformVariant({
  TargetPlatform.android,
  TargetPlatform.linux,
  TargetPlatform.windows,
});

void main() {
  testWidgets(
    'grid cell: «сті» typed fast keeps every letter in the search of the '
    'list under the cell',
    variant: _platforms,
    (tester) async {
      final rpc = standardRpc()..onValue('doc.get', invoiceJson());
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final goods = app.documentForm.table('goods');
      await goods.select(0, 'Номенклатура');
      final keys = app.screen.keys;
      // «с» opens the list; «т» is typed before the editor of the cell has the
      // focus, «і» after it.
      await keys.browserLetter(LogicalKeyboardKey.keyS, 'с');
      await keys.browserLetter(LogicalKeyboardKey.keyT, 'т');
      await tester.pump();
      await keys.browserLetter(LogicalKeyboardKey.keyI, 'і');
      await app.screen.awaitRefSuggest();
      expect(goods.editorText, 'сті');
      expect(goods.suggest, isShown);
      expect(rpc.lastParams('catalog.list')['search'], 'сті');
      expect(app.screen.picker, isNotShown);
    },
  );

  testWidgets(
    'grid cell: four letters typed within one frame are all kept',
    variant: _platforms,
    (tester) async {
      final rpc = standardRpc()..onValue('doc.get', invoiceJson());
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final goods = app.documentForm.table('goods');
      await goods.select(0, 'Номенклатура');
      final keys = app.screen.keys;
      await keys.browserLetter(LogicalKeyboardKey.keyS, 'с', frame: false);
      await keys.browserLetter(LogicalKeyboardKey.keyT, 'т', frame: false);
      await keys.browserLetter(LogicalKeyboardKey.keyI, 'і', frame: false);
      await keys.browserLetter(LogicalKeyboardKey.keyL, 'л', frame: false);
      await app.screen.awaitRefSuggest();
      expect(goods.editorText, 'стіл');
      expect(rpc.lastParams('catalog.list')['search'], 'стіл');
      await keys.browserLetter(LogicalKeyboardKey.keyE, 'е');
      await app.screen.awaitRefSuggest();
      expect(goods.editorText, 'стіле');
      expect(goods.suggest.rows, ['Стілець офісний']);
      expect(app.screen.picker, isNotShown);
    },
  );

  testWidgets(
    'header reference field: «алф» typed fast keeps every letter in the '
    'search of the list under the field',
    variant: _platforms,
    (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc()..onValue('doc.get', invoiceJson()),
        location: '/documents/$invoiceId',
      );
      final field = app.documentForm.field('counterparty');
      await field.focus();
      final keys = app.screen.keys;
      // The first letter replaces the value and the next ones follow it, one of
      // them before the list can open.
      await keys.browserLetter(LogicalKeyboardKey.keyF, 'а');
      await keys.browserLetter(LogicalKeyboardKey.keyK, 'л', frame: false);
      await tester.pump();
      await keys.browserLetter(LogicalKeyboardKey.keyA, 'ф');
      await app.screen.awaitRefSuggest();
      expect(field.text, 'алф');
      expect(app.screen.refSuggest('counterparty'), isShown);
      expect(app.screen.picker, isNotShown);
    },
  );

  testWidgets(
    'F4 and the name at once: every letter is in the search of the picker, also those after its search has the focus (web)',
    (tester) async {
      // The browser's text input is not the search's yet.
      refKeepsTypedKeys = true;
      addTearDown(() => refKeepsTypedKeys = kIsWeb);
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => false;
      addTearDown(() => browserTextFieldHasFocus = hasFocus);
      final app = await pumpApp(
        tester,
        standardRpc()..onValue('doc.get', invoiceJson()),
        location: '/documents/$invoiceId',
      );
      final field = app.documentForm.field('counterparty');
      await field.focus();
      final keys = app.screen.keys;
      await keys.keyThenType(LogicalKeyboardKey.f4, 'ал');
      // The search of the picker has the keyboard; the browser has not moved
      // its text input there yet.
      await keys.typeKeys('ф', settle: false);
      await app.screen.settle();
      expect(app.screen.picker, isShown);
      expect(app.screen.picker.searchText, 'алф');
    },
  );
}
