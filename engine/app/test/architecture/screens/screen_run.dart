// The generic run of the screens: every screen of the fixture
// (`test/support/screen_fixtures.dart`) is opened at 1280×700, with the whole
// menu pinned and with the strip of icons, and at 1920×1080, and is checked
// against each rule of `test/harness_core/screen_rules.dart`. A rule in the gate
// fails the test of the screen with its breaches. The breaches of a rule that
// only reports go, with `SCREENS_REPORT=<file>`, to that file as JSON lines
// (`{screen, window, rule, code, place, detail}`): a census of the screens for
// whoever fixes them.
import 'dart:convert';
import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui_prefs.dart';

import '../../harness_core/harness.dart';
import '../../harness_core/screen_rules.dart';
import '../../support/app_fonts.dart';
import '../../support/fake_rpc.dart';
import '../../support/screen_fixtures.dart';
import '../../support/test_app.dart';

/// The window sizes of the run: the smallest a laptop leaves and a common
/// monitor.
const runWindows = [Size(1280, 700), Size(1920, 1080)];

/// How each screen is laid out in the run: the window and whether the whole
/// menu is pinned beside the page. The smallest window has both: the pinned
/// menu leaves the page the least width, the strip of icons with the bar over
/// the page, as the program starts, the least height.
final _runLayouts = [
  (window: runWindows.first, pinned: true),
  (window: runWindows.first, pinned: false),
  (window: runWindows.last, pinned: false),
];

/// A screen of the run.
class ScreenCase {
  const ScreenCase(this.name, this.location, {this.mainTable, this.open});

  /// What the screen is, in the names of the census: `document:<type>`,
  /// `catalog:<type>`, `report:<code>`, `page:<route>`, `dialog:<id>`.
  final String name;

  /// The address the app is opened at.
  final String location;

  /// The main table that the UX-R1 budget covers: the first table part of a
  /// document or of a catalog card (with [sampleRows] rows); `null` if the
  /// screen has none.
  final String? mainTable;

  /// Brings the screen up once the app is at [location] (forms a report, opens
  /// a dialog); `null` if the address alone is the screen.
  final Future<void> Function(TestApp app)? open;
}

String? _reportFile() {
  final f = Platform.environment['SCREENS_REPORT'];
  return f == null || f.isEmpty ? null : f;
}

/// Writes the breaches of [screen] in [window] to the report of the run.
void _report(ScreenCase screen, Size window, List<ScreenBreach> breaches) {
  final file = _reportFile();
  if (file == null || breaches.isEmpty) return;
  // The rows of a table are one place: `table:goods/*/field:amount`.
  String row(String s) => s.replaceAll(RegExp(r'/\d+/'), '/*/');
  final lines = <String>{
    for (final b in breaches)
      jsonEncode({
        'screen': screen.name,
        'window': '${window.width.round()}×${window.height.round()}',
        'rule': b.rule?.name ?? 'coverage',
        'code': b.rule?.code ?? '',
        'place': row(b.place),
        'detail': row(b.detail),
      }),
  };
  File(file).writeAsStringSync('${lines.join('\n')}\n', mode: FileMode.append);
}

/// A test for each of [screens]: it is opened with the server [rpc] at each of
/// [runWindows] and checked against the rules.
///
/// While no rule is in the gate and no report is requested, only the first
/// screen of [screens] runs: the run itself stays tested, and the gate does not
/// pay for a census nobody reads. Moving a rule to the gate makes the whole run
/// execute.
void runScreens(List<ScreenCase> screens, FakeRpc Function() rpc) {
  final whole =
      _reportFile() != null ||
      ScreenRule.values.any((r) => r.state == RuleState.gate);
  // The text of the program, as the accountant sees it: what a screen cuts is
  // measured in its fonts, not in the squares of the test font.
  setUpAll(loadAppFonts);
  for (final screen in screens) {
    testWidgets(
      '${screen.name}: the rules of the screens at 1280×700 and 1920×1080',
      skip: !whole && screen != screens.first,
      (tester) async {
        final semantics = tester.ensureSemantics();
        // A layout overflow is a breach of the screen, not a crash of the run:
        // it is collected while the screen is checked. Any other error still
        // reaches the test.
        final overflows = <ScreenBreach>[];
        final previous = FlutterError.onError;
        FlutterError.onError = (details) {
          final b = overflowBreach(details);
          if (b == null) {
            previous?.call(details);
          } else if (!overflows.any((o) => o.place == b.place)) {
            overflows.add(b);
          }
        };
        final app = await pumpApp(
          tester,
          rpc(),
          location: screen.location,
          window: runWindows.first,
          foldedMenu: !_runLayouts.first.pinned,
        );
        await screen.open?.call(app);
        // A screen the fixture has no data for shows an error: the report says
        // so, and its rules are still checked.
        if (screen.name.startsWith('dialog:') &&
            app.screen.count(AppDialogHarness.kind) == 0 &&
            app.screen.count(PickerDialogHarness.kind) == 0) {
          _report(screen, runWindows.first, [
            ScreenBreach(null, 'dialog', 'діалог не відкрився'),
          ]);
        }
        final errors = [
          for (final e in app.screen.all(ErrorPanelHarness.kind)) e.text,
          for (final e in app.screen.all(ErrorBannerHarness.kind)) e.text,
        ];
        if (errors.isNotEmpty) {
          _report(screen, runWindows.first, [
            ScreenBreach(null, 'error', errors.join(' / ')),
          ]);
        }
        final gated = <String>[];
        for (final (:window, :pinned) in _runLayouts) {
          app.container.read(interfacePrefsProvider.notifier).restore({
            UiPrefKeys.navCollapsed: !pinned,
          });
          tester.view.physicalSize = window;
          await tester.pumpAndSettle();
          final found = [
            ...overflows,
            ...await app.screen.breaches(
              mainTable: window == runWindows.first ? screen.mainTable : null,
              mainRows: sampleRows,
            ),
          ];
          overflows.clear();
          _report(screen, window, [
            for (final b in found)
              if (b.rule?.state == RuleState.reports) b,
          ]);
          gated.addAll([
            for (final b in found)
              if (b.rule?.state == RuleState.gate)
                '${window.width.round()}${pinned ? ', whole menu' : ''}: $b',
          ]);
        }
        FlutterError.onError = previous;
        semantics.dispose();
        expect(gated, isEmpty, reason: '${screen.name}: правила в гейті');
      },
    );
  }
}
