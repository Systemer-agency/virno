// On a phone, the actions that a module adds to the document form
// (`documentForm.actions`) fold into the single «⋮» like the built-in ones, and
// on the desktop they stay buttons. The module is made up and adds to every
// document form (`documentForm.add`): no type of the program is named, and
// nothing in the module is written for the phone.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/features/documents/document_extensions.dart';
import 'package:oblik/features/documents/document_slots.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';

const _fill = 'test_fill.fill';
const _check = 'test_fill.check';

ClientModule _module(List<String> log) => ClientModule(
  'test_fill',
  label: 'Заповнення',
  contributes: [
    documentForm.add(
      DocumentExtension(
        actions: (ctx) => [
          AppAction(
            id: _fill,
            label: 'Заповнити з модуля',
            run: () async {
              log.add(_fill);
              return null;
            },
          ),
          AppAction(
            id: _check,
            label: 'Перевірити модулем',
            run: () async {
              log.add(_check);
              return null;
            },
          ),
        ],
      ),
    ),
  ],
);

Future<TestApp> _open(WidgetTester tester, List<String> log, Size window) =>
    pumpApp(
      tester,
      standardRpc()..onValue('doc.get', invoiceJson()),
      location: '/documents/$invoiceId',
      modules: [_module(log)],
      window: window,
    );

void main() {
  testWidgets('a phone: the actions of a module are entries of the one «⋮» '
      'of the title bar, beside the built-in ones, and run from there', (
    tester,
  ) async {
    final log = <String>[];
    final app = await _open(tester, log, WindowSize.phone);
    final bar = app.screen
        .first(PageFrameHarness.kind)
        .first(ActionFoldHarness.kind);
    expect(bar.actionIds, isNot(contains(_fill)));
    // The form keeps «Записати» and «Провести»; the rest are entries of its
    // «⋮», which is the only «⋮» of the screen, so there is one menu.
    expect(bar.menus, 1);
    final menu = await app.documentForm.openMore();
    expect(
      menu.labels,
      containsAllInOrder(['Заповнити з модуля', 'Перевірити модулем']),
    );
    await menu.item(const Key('action-menu-$_check')).touch();
    expect(log, [_check]);
  });

  // The desktop is tested at 1920×1080: with two more buttons in the title bar,
  // the test font (glyphs 1 em square, wider than the real ones) leaves the
  // banner of the form a fraction of a pixel short at 1280×700 (the 1280×700
  // case of the journal is in one_menu_test.dart).
  testWidgets('the desktop: the actions of a module stay buttons', (
    tester,
  ) async {
    final log = <String>[];
    final app = await _open(tester, log, const Size(1920, 1080));
    final bar = app.screen
        .first(PageFrameHarness.kind)
        .first(ActionFoldHarness.kind);
    expect(bar.actionIds, containsAllInOrder([_fill, _check]));
    // The only «⋮» is the form's, with its own entries: nothing is folded into
    // it.
    expect(bar.menus, 1);
    final menu = await app.documentForm.openMore();
    expect(menu.labels, isNot(contains('Заповнити з модуля')));
    await app.documentForm.moreButton.tap();
    await app.screen.button(const Key('action-$_fill')).tap();
    expect(log, [_fill]);
  });
}
