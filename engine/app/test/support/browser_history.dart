// A browser history for the tests of «Назад» in a browser (`BackHistory`): the
// entries the router reports (`SystemNavigator.routeInformationUpdated`, a new
// one or a replacement of the current one) and those pushed by the layers over
// a page, plus «назад» as a browser makes it: one entry back, then the router
// hears of that entry (`pushRouteInformation`, as the web engine reports it on
// `popstate`), a moment after the call.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/page_back_keys/page_back_keys.dart';

import '../harness_core/harness.dart';

/// Installs a browser history for the test [tester] (taken away at its
/// end).
BrowserHistory browserHistory(WidgetTester tester) {
  // Read before it is replaced: a top-level `final` would be read lazily at the
  // teardown and get the fake itself, leaving it to the later tests.
  final platform = BackHistory.current;
  final history = BrowserHistory._(tester);
  BackHistory.current = history;
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(SystemChannels.navigation, (call) async {
    if (call.method == 'routeInformationUpdated') {
      final args = call.arguments as Map;
      history._reported(
        RouteInformation(
          uri: Uri.parse(args['uri'] as String),
          state: args['state'],
        ),
        replace: args['replace'] as bool? ?? false,
      );
    }
    return null;
  });
  addTearDown(() {
    BackHistory.current = platform;
    messenger.setMockMethodCallHandler(SystemChannels.navigation, null);
  });
  return history;
}

class BrowserHistory extends BackHistory {
  BrowserHistory._(this._tester);

  final WidgetTester _tester;

  /// The history entries, oldest first.
  final entries = <RouteInformation>[];

  /// The index of the current browser entry.
  int index = -1;

  /// How many entries the layers pushed ([push]) and took back ([back]).
  int pushes = 0;
  int backs = 0;

  /// The paths of the entries up to the browser's current one.
  List<String> get paths => [
    for (final e in entries.take(index + 1)) e.uri.path,
  ];

  /// The path of the browser's current entry.
  String get current => entries[index].uri.path;

  @override
  bool get browser => true;

  @override
  void push(RouteInformation entry) {
    pushes++;
    _add(entry);
  }

  @override
  void back() {
    backs++;
    if (holdBacks) {
      _held++;
      return;
    }
    // A browser goes back a moment later and tells the page then.
    scheduleMicrotask(_goBack);
  }

  /// A slow browser: the «назад» the layers request ([back]) waits for
  /// [releaseBacks] (as when a dialog is opened again before the browser has
  /// gone back for the closed one).
  bool holdBacks = false;
  int _held = 0;

  /// The browser performs the «назад» it held and goes on immediately.
  Future<void> releaseBacks() async {
    holdBacks = false;
    for (; _held > 0; _held--) {
      _goBack();
    }
    await HarnessSettle.run(_tester);
  }

  /// «Назад» of the browser pressed by the user: the button, the Android
  /// gesture or Alt+← of the browser.
  Future<void> personBack() async {
    _goBack();
    await HarnessSettle.run(_tester);
  }

  /// «Вперед» of the browser pressed by the user.
  Future<void> personForward() async {
    if (index >= entries.length - 1) return;
    index++;
    _tell(entries[index]);
    await HarnessSettle.run(_tester);
  }

  void _reported(RouteInformation entry, {required bool replace}) {
    if (replace && index >= 0) {
      entries[index] = entry;
    } else {
      _add(entry);
    }
  }

  void _add(RouteInformation entry) {
    entries
      ..removeRange(index + 1, entries.length)
      ..add(entry);
    index = entries.length - 1;
  }

  void _goBack() {
    if (index <= 0) return;
    index--;
    _tell(entries[index]);
  }

  /// The browser shows [entry] and tells the router (`popstate`).
  void _tell(RouteInformation entry) {
    unawaited(
      _tester.binding.defaultBinaryMessenger.handlePlatformMessage(
        SystemChannels.navigation.name,
        SystemChannels.navigation.codec.encodeMethodCall(
          MethodCall('pushRouteInformation', {
            'location': entry.uri.toString(),
            'state': entry.state,
          }),
        ),
        (_) {},
      ),
    );
  }
}
