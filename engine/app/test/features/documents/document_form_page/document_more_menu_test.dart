// «⋮» of a document form is the only menu of its actions: `ActionMoreButton`
// with the form's entries, not a separate menu beside the generic one. The
// entries keep their identifiers (`action:<id>`). A module made up for the test
// adds an action and a menu entry (`DocumentExtension.menu`) to every form
// (`documentForm.add`); nothing in it is written for the phone, and no type of
// the program is named.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/actions/app_action.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/documents/document_extensions.dart';
import 'package:oblik/features/documents/document_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _act = 'test_menu.weigh';
const _entry = 'test_menu.export';

ClientModule _module(List<String> log) => ClientModule(
  'test_menu',
  label: 'Меню',
  contributes: [
    documentForm.add(
      DocumentExtension(
        actions: (ctx) => [
          AppAction(
            id: _act,
            label: 'Зважити модулем',
            run: () async {
              log.add(_act);
              return null;
            },
          ),
        ],
        menu: (ctx) => [
          DocumentMenuEntry(
            id: _entry,
            label: 'Вивантажити модулем',
            icon: DsIcons.upload,
            onPressed: () => log.add(_entry),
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

/// The identifiers of the form's entries, which must stay the same (the
/// driver's README).
const _formIds = [
  'action:doc-mark-deleted',
  'action:doc-copy',
  'action:doc-based-on',
  'action:doc-help',
  'action:open-panel-movements',
  'action:open-panel-related',
  'action:open-panel-versions',
];

void main() {
  testWidgets('the desktop: one «⋮» with the entries of the form and of the '
      'module; the action of the module stays a button', (tester) async {
    final log = <String>[];
    final app = await _open(tester, log, const Size(1920, 1080));
    final form = app.documentForm;
    final bar = app.screen
        .first(PageFrameHarness.kind)
        .first(ActionFoldHarness.kind);
    expect(bar.menus, 1);
    expect(bar.actionIds, contains(_act));

    final menu = await form.openMore();
    for (final id in [..._formIds, 'action:$_entry']) {
      expect(app.screen.hasId(id), isTrue, reason: id);
    }
    expect(menu.labels, isNot(contains('Зважити модулем')));
    expect(
      menu.labels,
      containsAllInOrder([
        'Позначити на вилучення',
        'Скопіювати',
        // The shortcut of «На підставі ▾».
        'Ввести на підставі (Alt+B)',
        'Вивантажити модулем',
        'Довідка про документ (F1)',
        'Результат проведення (Ctrl+Shift+D)',
      ]),
    );
    await menu.item(const Key(_entry)).click();
    expect(log, [_entry]);
  });

  testWidgets('a phone: the buttons the form leaves out, its entries and '
      'those of the module are one menu; a finger chooses from it', (
    tester,
  ) async {
    final log = <String>[];
    final app = await _open(tester, log, WindowSize.phone);
    final form = app.documentForm;
    final bar = app.screen
        .first(PageFrameHarness.kind)
        .first(ActionFoldHarness.kind);
    expect(bar.menus, 1);
    expect(bar.actionIds, isNot(contains(_act)));

    await form.moreButton.touch();
    final menu = MenuHarness(tester);
    for (final id in [..._formIds, 'action:$_act', 'action:$_entry']) {
      expect(app.screen.hasId(id), isTrue, reason: id);
    }
    // The module's action comes first (it has no button), then the form's own.
    expect(menu.labels.first, 'Зважити модулем');
    expect(menu.labels, contains('Довідка про документ'));
    expect(menu.labels, isNot(contains('Довідка про документ (F1)')));
    await menu.item(const Key('action-menu-$_act')).touch();
    expect(log, [_act]);

    await form.moreButton.touch();
    final again = MenuHarness(tester);
    final entry = again.item(const Key(_entry));
    await entry.ensureVisible();
    await entry.touch();
    expect(log, [_act, _entry]);
  });
}
