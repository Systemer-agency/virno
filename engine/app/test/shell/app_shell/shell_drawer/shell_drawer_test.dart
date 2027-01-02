// «Розділи» of a phone on the motion tokens: it slides in from the left
// with its scrim over `DsDuration.drawerOpen`, the keyboard is in it
// immediately, and the scrim, a swipe, Esc and the system «назад» close it. The
// drawer goes, not the page under it (`BackLayers`).
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/page_back_keys/page_back_keys.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/app_shell/app_shell.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

class _FakeHistory extends BackHistory {
  _FakeHistory(this._tester);

  final WidgetTester _tester;
  final pushed = <RouteInformation>[];
  int backs = 0;

  @override
  bool get browser => true;

  @override
  void push(RouteInformation entry) => pushed.add(entry);

  /// Like a browser: a moment later it shows the entry under the layer's one
  /// (the same page) and notifies the router (`popstate`; the layers wait for
  /// it before they push the next entry).
  @override
  void back() {
    backs++;
    final under = pushed.last;
    scheduleMicrotask(
      () => unawaited(
        _tester.binding.defaultBinaryMessenger.handlePlatformMessage(
          SystemChannels.navigation.name,
          SystemChannels.navigation.codec.encodeMethodCall(
            MethodCall('pushRouteInformation', {
              'location': under.uri.toString(),
              'state': under.state,
            }),
          ),
          (_) {},
        ),
      ),
    );
  }
}

_FakeHistory _browser(WidgetTester tester) {
  // Read before it is replaced.
  final platform = BackHistory.current;
  final history = _FakeHistory(tester);
  BackHistory.current = history;
  addTearDown(() => BackHistory.current = platform);
  return history;
}

/// The addresses the router reports to the browser
/// (`SystemNavigator.routeInformationUpdated`): the path and whether it
/// replaces the browser's current entry.
List<(String, bool)> _reported(WidgetTester tester) {
  final reported = <(String, bool)>[];
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(SystemChannels.navigation, (call) async {
    if (call.method == 'routeInformationUpdated') {
      final args = call.arguments as Map;
      reported.add((
        Uri.parse(args['uri'] as String).path,
        args['replace'] as bool? ?? false,
      ));
    }
    return null;
  });
  addTearDown(
    () => messenger.setMockMethodCallHandler(SystemChannels.navigation, null),
  );
  return reported;
}

Future<TestApp> _phone(WidgetTester tester, {String location = '/'}) {
  addTearDown(BackLayers.reset);
  return pumpApp(
    tester,
    standardRpc(),
    location: location,
    window: WindowSize.phone,
  );
}

/// The page of the sections is as wide as the phone.
final _width = WindowSize.phone.width;

void main() {
  testWidgets('it slides in through the frames with its scrim; the keyboard '
      'is in the menu at once', (tester) async {
    final app = await _phone(tester);
    final ShellDrawerHarness drawer = app.shell.drawer;
    expect(drawer.panel, isNotShown);

    await app.shell.navMenuButton.tapWithoutSettle();
    await tester.pump();
    expect(drawer.isOpen, isTrue);
    expect(drawer.menuHasFocus, isTrue, reason: 'the focus does not wait');
    await tester.pump(DsDuration.drawerOpen ~/ 2);
    expect(drawer.isMoving, isTrue);
    expect(drawer.position, inExclusiveRange(0.2, 1));
    expect(drawer.panel.rect.left, inExclusiveRange(-_width, 0));

    await tester.pumpAndSettle();
    expect(drawer.position, 1);
    expect(drawer.panel.rect.left, 0);
    expect(drawer.panel.rect.width, _width);
    expect(drawer.scrim, isShown);
  });

  testWidgets('the scrim beside the menu of a phone held landscape closes it', (
    tester,
  ) async {
    addTearDown(BackLayers.reset);
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: WindowSize.phoneLandscape,
    );
    final drawer = app.shell.drawer;
    await app.shell.openNavMenu();
    expect(drawer.panel.rect.width, SideNavigation.wideWidth);
    await drawer.tapScrim();
    expect(drawer.panel, isNotShown);
    expect(app.location, '/');
  });

  testWidgets('Esc closes it; the keyboard goes back to «Розділи»', (
    tester,
  ) async {
    final app = await _phone(tester);
    final drawer = app.shell.drawer;
    await app.shell.navMenuButton.focus();
    await app.shell.navMenuButton.keys.enter();
    expect(drawer.menuHasFocus, isTrue);
    await drawer.panel.keys.escape();
    expect(drawer.panel, isNotShown);
    expect(app.shell.navMenuButton.hasFocus, isTrue);
  });

  testWidgets('a swipe to the left closes it, a short one gives it back', (
    tester,
  ) async {
    final app = await _phone(tester);
    final drawer = app.shell.drawer;
    await app.shell.navMenuButton.touch();
    await drawer.panel.touchAndDrag(const Offset(-40, 0));
    expect(drawer.position, 1, reason: 'not past the half: back in');
    await drawer.panel.touchAndDrag(const Offset(-250, 0));
    expect(drawer.panel, isNotShown);
    expect(app.location, '/');
  });

  // A limitation of the help «Телефон і планшет»: «Розділи» opens by its button
  // only, not by a swipe from the left edge.
  testWidgets('a swipe from the left edge does not open it; «Розділи» does', (
    tester,
  ) async {
    final app = await _phone(tester);
    final drawer = app.shell.drawer;
    await drawer.swipeFromLeftEdge();
    expect(drawer.isOpen, isFalse);
    expect(drawer.panel, isNotShown);
    await app.shell.navMenuButton.touch();
    expect(drawer.panel, isShown);
  });

  testWidgets('after a swipe the panel goes on from where the finger left '
      'it: no jump of the curve when the finger lifts', (tester) async {
    final app = await _phone(tester);
    final drawer = app.shell.drawer;
    await app.shell.navMenuButton.touch();

    // Past the half: it closes from 0.4, never jumping back in.
    final out = await drawer.swipeFrames(Offset(-0.6 * _width, 0));
    expect(out.first, closeTo(0.4, 0.02));
    for (var i = 1; i < out.length; i++) {
      expect(out[i], lessThanOrEqualTo(out[i - 1]), reason: 'frame $i: $out');
    }
    expect(drawer.panel, isNotShown);

    // Not past halfway: it slides back in from 0.8, never jumping ahead.
    await app.shell.navMenuButton.touch();
    final back = await drawer.swipeFrames(Offset(-0.2 * _width, 0));
    expect(back.first, closeTo(0.8, 0.02));
    expect(back[1] - back[0], lessThan(0.1), reason: 'the first frame: $back');
    for (var i = 1; i < back.length; i++) {
      expect(back[i], greaterThanOrEqualTo(back[i - 1]), reason: '$back');
    }
    expect(drawer.position, 1);
  });

  testWidgets('Alt+digit from the drawer opens the section and closes it', (
    tester,
  ) async {
    final app = await _phone(tester);
    await app.shell.openNavMenu();
    await app.shell.drawer.panel.keys.alt(LogicalKeyboardKey.digit4);
    expect(app.location, '/section/inventory');
    expect(app.shell.drawer.panel, isNotShown);
  });

  testWidgets('without the animations of the system it is there and gone at '
      'once', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final app = await _phone(tester);
    final drawer = app.shell.drawer;
    await app.shell.navMenuButton.tapWithoutSettle();
    await tester.pump();
    expect(drawer.position, 1);
    expect(drawer.isMoving, isFalse);
    await drawer.panel.keys.escape();
    expect(drawer.panel, isNotShown);
  });

  group('the system «назад» closes what is over the page first', () {
    testWidgets('a build with its own window: the drawer goes, the page '
        'stays; the next «назад» is the page\'s', (tester) async {
      final app = await _phone(tester, location: '/reports/trial_balance');
      final keys = app.screen.first(PageBackKeysHarness.kind);
      await app.shell.openNavMenu();
      expect(await keys.systemBack(), isTrue);
      expect(app.shell.drawer.panel, isNotShown);
      expect(app.location, '/reports/trial_balance');
      expect(BackLayers.any, isFalse);

      expect(await keys.systemBack(), isTrue);
      expect(app.location, '/reports');
    });

    testWidgets('a browser: the drawer has an entry of its own; «назад» of '
        'the browser closes it and the page stays', (tester) async {
      final history = _browser(tester);
      final app = await _phone(tester, location: '/reports/trial_balance');
      await app.shell.openNavMenu();
      expect(history.pushed, hasLength(1));
      expect(history.pushed.single.uri.path, '/reports/trial_balance');

      await app.shell.docks.browserBack(history.pushed.single);
      expect(app.shell.drawer.panel, isNotShown);
      expect(app.location, '/reports/trial_balance');
      expect(history.backs, 0, reason: 'the browser took the entry itself');
    });

    testWidgets('a browser: closed by Esc it takes its entry back; closed '
        'by a section it leaves the entry under the new page', (tester) async {
      final history = _browser(tester);
      final app = await _phone(tester);
      await app.shell.openNavMenu();
      await app.shell.drawer.panel.keys.escape();
      expect(history.backs, 1);

      await app.shell.openNavMenu();
      expect(history.pushed, hasLength(2));
      final reported = _reported(tester);
      await app.shell.section('reporting').tap();
      expect(app.location, '/section/reporting');
      expect(history.backs, 1, reason: 'no «назад» racing the new address');
      // The new page replaces the drawer's entry, so one «назад» from it leads
      // to the page under the drawer, not the same page again.
      expect(reported, [('/section/reporting', true)]);

      // A section by its key without the drawer: a new entry, as ever.
      await app.shell.sectionByKey(4);
      expect(app.location, '/section/inventory');
      expect(reported.last, ('/section/inventory', false));

      // Choosing the page's own section in the drawer closes it and takes its
      // entry back, with no new address over it.
      await app.shell.openNavMenu();
      expect(history.pushed, hasLength(3));
      final before = reported.length;
      await app.shell.section('inventory').tap();
      expect(app.shell.drawer.panel, isNotShown);
      expect(app.location, '/section/inventory');
      expect(history.backs, 2);
      expect(reported.skip(before).where((r) => !r.$2), isEmpty);
    });
  });
}
