// A dialog keeps the keyboard (core/ui/app_dialog/app_dialog.dart,
// `KeepsFocus`): code of the page under a dialog that requests focus (a row tap
// decided after the double-click delay, a list refocusing itself after a
// reload) must not move the focus behind the dialog. There the page's keys
// (Ins, F2, Del, Enter of its `CallbackShortcuts`) would act while the dialog
// is open, and Esc would no longer close it.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../features/bases/bases_manager/bases_manager_test.dart'
    show basesLocation, basesRpc;
import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'dialog_focus_trap_harness.dart';

void main() {
  testWidgets('Bases of the login screen: a row tap decided after Del '
      'opened «Видалити…» does not hand Ins to the list', (tester) async {
    final app = await pumpApp(tester, basesRpc(), location: basesLocation);
    final screen = app.screen;
    // «Моя тестова ТОВ».
    await baseRow(screen, 'moia-testova-tov-3c4d').tapWithoutSettle();
    // Del before the row's tap is decided (double-click delay): the tap
    // then refocuses the list under the dialog.
    await screen.keys.deleteRow();
    final delete = screen.byKey(
      AppDialogHarness.kind,
      const Key('confirm-by-name-dialog'),
    );
    expect(delete, isShown);
    expect(delete.hasFocus, isTrue);

    // Ins of the list («Створити базу…») does not act behind the dialog.
    await screen.keys.insertRow();
    expect(basesList(screen), isShown);
    expect(delete, isShown);
    // Esc still closes the dialog.
    await screen.keys.escape();
    expect(delete, isNotShown);
  });

  // Every page with its own keys: a focus request by the page while a dialog is
  // open is turned back, and the page's keys do nothing.
  final pages = <(String, FakeRpc Function())>[
    (basesLocation, basesRpc),
    ('/documents', standardRpc),
    ('/catalogs/counterparty', standardRpc),
    ('/documents/$invoiceId', standardRpc),
  ];
  for (final (location, rpc) in pages) {
    testWidgets('$location: the page cannot take the focus from a dialog', (
      tester,
    ) async {
      final app = await pumpApp(tester, rpc(), location: location);
      final screen = app.screen;
      final page = screen.focusedNode;
      expect(page, isNotNull, reason: 'the page holds the focus');
      final opened = showAppDialog<void>(
        page!.context!,
        builder: (_) => const AppDialog(
          key: Key('probe-dialog'),
          title: 'Діалог',
          // The field keeps the focus: Enter is the field's, not «Скасувати».
          dismissAutofocus: false,
          child: TextField(autofocus: true),
        ),
      );
      await tester.pumpAndSettle();
      final probe = screen.byKey(
        AppDialogHarness.kind,
        const Key('probe-dialog'),
      );
      expect(probe.hasFocus, isTrue);
      final before = app.location;

      // The page asks for the focus behind the dialog.
      page.requestFocus();
      await tester.pumpAndSettle();
      expect(probe.hasFocus, isTrue);

      for (final key in [
        LogicalKeyboardKey.insert,
        LogicalKeyboardKey.f2,
        LogicalKeyboardKey.delete,
        LogicalKeyboardKey.enter,
      ]) {
        await screen.keys.press(key);
      }
      expect(screen.dialogCount, 1);
      expect(app.location, before);

      await screen.keys.escape();
      await opened;
      expect(screen.dialogCount, 0);
    });
  }
}
