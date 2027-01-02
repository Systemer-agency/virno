// The bar under the page of a phone held upright: the desk, the sections, «+», the
// journal and the search. It marks the place that is open in the colour of its
// section, and leaves the room to the keyboard of the phone.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/app_shell/phone_bar/phone_bar.dart';

import '../../../features/sections/section_page/create_sheet/create_sheet_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_workspace.dart';
import '../../../support/test_app.dart';

/// The sections with their workplaces: what «+» offers is there.
FakeRpc _rpc() {
  final rpc = standardRpc();
  fakeWorkspace(rpc);
  return rpc;
}

void main() {
  testWidgets('the entries stand in one line under the page, each wide enough '
      'for a finger; each opens its place', (tester) async {
    final app = await pumpApp(tester, _rpc(), window: WindowSize.phone);
    final shell = app.shell;
    final PhoneBarHarness bar = shell.phoneBar;
    expect(bar.labels, ['Стіл', 'Розділи', 'Журнал', 'Пошук']);
    expect(bar.rect.bottom, WindowSize.phone.height);
    final entries = [
      bar.desk,
      bar.sections,
      bar.create,
      bar.journal,
      bar.search,
    ];
    for (final (i, entry) in entries.indexed) {
      expect(entry.size.width, greaterThanOrEqualTo(44), reason: '$i');
      expect(entry.size.height, greaterThanOrEqualTo(44), reason: '$i');
      if (i > 0) {
        expect(
          entry.rect.left,
          greaterThanOrEqualTo(entries[i - 1].rect.right - 0.01),
        );
      }
    }

    expect(bar.place, PhonePlace.desk);
    await bar.journal.touch();
    expect(app.location, '/documents');
    expect(bar.place, PhonePlace.journal);
    await bar.search.touch();
    expect(shell.palette, isShown);
    await shell.palette.keys.escape();
    await bar.desk.touch();
    expect(app.location, '/');
    expect(bar.place, PhonePlace.desk);
  });

  testWidgets(
    '«Розділи» opens the tiles and puts them away; the bar stays over '
    'them',
    (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: WindowSize.phone,
      );
      final shell = app.shell;
      final bar = shell.phoneBar;
      await bar.sections.touch();
      expect(shell.navDrawer, isShown);
      expect(bar.place, PhonePlace.sections);
      expect(shell.navDrawer.rect.bottom, lessThanOrEqualTo(bar.rect.top));
      await bar.sections.touch();
      expect(shell.navDrawer, isNotShown);
      expect(bar.place, PhonePlace.desk);

      // Another entry puts them away too.
      await bar.sections.touch();
      await bar.journal.touch();
      expect(shell.navDrawer, isNotShown);
      expect(app.location, '/documents');
    },
  );

  testWidgets(
    '«+» offers the documents of the open section, on other pages the '
    'everyday ones',
    (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/section/sales',
        window: WindowSize.phone,
      );
      await app.shell.phoneBar.create.touch();
      var sheet = app.screen.first(CreateSheetHarness.kind);
      final sales = sheet.labels;
      expect(sales, isNotEmpty);
      await sheet.keys.escape();

      await app.shell.phoneBar.desk.touch();
      await app.shell.phoneBar.create.touch();
      sheet = app.screen.first(CreateSheetHarness.kind);
      expect(sheet.labels, contains(sales.first));
      expect(sheet.labels, isNot(sales));
      await sheet.keys.escape();
    },
  );

  testWidgets('the page gets the room of the bar while the keyboard is on the '
      'screen and when the phone is held landscape', (tester) async {
    final app = await pumpApp(tester, standardRpc(), window: WindowSize.phone);
    final shell = app.shell;
    expect(shell.phoneBar, isShown);
    expect(shell.topBar.paletteButton, isNotShown);

    tester.view.viewInsets = const FakeViewPadding(bottom: 300);
    await tester.pumpAndSettle();
    expect(shell.phoneBar, isNotShown);
    tester.view.resetViewInsets();
    await tester.pumpAndSettle();
    expect(shell.phoneBar, isShown);

    tester.view.physicalSize = WindowSize.phoneLandscape;
    await tester.pumpAndSettle();
    expect(shell.phoneBar, isNotShown);
    expect(shell.topBar.navMenu, isShown);
    expect(shell.topBar.paletteButton, isShown);
  });

  testWidgets('a wide window has none', (tester) async {
    final app = await pumpApp(tester, standardRpc());
    expect(app.shell.phoneBar, isNotShown);
  });

  testWidgets('the entry that is open lies on the colour of its section', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/section/sales',
      window: WindowSize.phone,
      store: {'session.period': '2026-03', 'ui.theme': 'virno'},
    );
    final bar = app.shell.phoneBar;
    final band = DsSections.maybeOf(app.shell.element)!
        .of(DsSectionKind.sales)
        .band;
    expect(bar.fillOf(bar.sections), band);
    expect(bar.fillOf(bar.desk), isNot(band));
  });
}
