// The dialog seam (core/ui/app_dialog/app_dialog.dart): every dialog goes
// through `showAppDialog`, whose `DialogHost` keeps the focus in the dialog
// and, for a page-bound one, closes it together with the page under it, since a
// picker must not write its choice into a form that is gone.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

Future<Object?> _open(TestApp app, {required bool pageBound}) {
  final page = app.screen.focusedNode;
  expect(page, isNotNull, reason: 'the page holds the focus');
  return showAppDialog<Object?>(
    page!.context!,
    pageBound: pageBound,
    builder: (_) => const AppDialog(
      key: Key('probe-dialog'),
      title: 'Діалог',
      child: Text('Вміст'),
    ),
  );
}

void main() {
  testWidgets('a page-bound dialog closes with null when the page changes', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), location: '/documents');
    final result = _open(app, pageBound: true);
    await tester.pumpAndSettle();
    final DialogHostHarness host = app.screen.dialogHost;
    expect(host, isShown);
    expect(host.isPageBound, isTrue);
    final KeepsFocusHarness trap = host.keepsFocus;
    expect(trap, isShown);
    final ClosesWithPageHarness guard = host.closesWithPage;
    expect(guard, isShown);
    expect(host, showsText('Вміст'));

    app.router.go('/catalogs/counterparty');
    await tester.pumpAndSettle();
    expect(app.screen.dialogHostCount, 0);
    expect(await result, isNull);
  });

  testWidgets('a dialog that is not page-bound stays over the new page', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), location: '/documents');
    _open(app, pageBound: false).ignore();
    await tester.pumpAndSettle();
    final host = app.screen.dialogHost;
    expect(host.isPageBound, isFalse);
    expect(host.keepsFocus, isShown);
    expect(host.closesWithPage, isNotShown);

    app.router.go('/catalogs/counterparty');
    await tester.pumpAndSettle();
    expect(app.screen.dialogHostCount, 1);
    await app.screen.keys.escape();
    expect(app.screen.dialogHostCount, 0);
  });
}
