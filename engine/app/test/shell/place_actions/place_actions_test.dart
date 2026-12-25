// `PlaceActions` and `Place.actionsOf` («Дії біля місця»): the actions that
// modules put at a place become actions of the screen's host (the first one
// gets the key of the place), their buttons are drawn at the place (text beside
// the refusal, icons beside «Провести»), and a press runs the action through
// the host. If nothing is added, nothing is drawn. The forms that hold the
// places are tested in document_place_actions_test.dart and
// catalog_place_actions_test.dart.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/actions/action_host/action_host.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/place_actions/place_actions.dart';

import '../../harness_core/harness.dart';
import 'place_actions_harness.dart';

const _post = PostPlace(
  type: 'trade.sales_invoice',
  posted: false,
  unsaved: true,
  deletionMark: false,
  version: 0,
);

/// The place beside «Провести» as the form reports it now; `null` if there is
/// none.
PostPlace? _now = _post;

/// Pumps the place beside «Провести» with the actions of [modules] in a host.
Future<void> _pump(
  WidgetTester tester,
  List<ClientModule> modules, {
  PlaceLook look = PlaceLook.text,
}) async {
  await tester.pumpWidget(
    ProviderScope(
      child: MaterialApp(
        theme: AppTheme.of(),
        home: Scaffold(
          body: Consumer(
            builder: (context, ref, _) {
              final buttons = Place.post.actionsOf(
                ActiveModules(modules),
                () => _now,
                context: context,
                ref: ref,
              );
              return ActionHost(
                actions: [for (final b in buttons) b.action],
                child: Row(
                  children: [PlaceActions(actions: buttons, look: look)],
                ),
              );
            },
          ),
        ),
      ),
    ),
  );
}

final _seen = <PostPlace>[];

ClientModule _module(String code, List<String> ids, {bool hidden = false}) =>
    ClientModule(
      code,
      label: code,
      contributes: [
        for (final id in ids)
          postPlace.add(
            PlaceAction(
              id: id,
              label: 'Дія $id',
              icon: DsIcons.docPosted,
              shown: (place) => !hidden && !place.posted,
              run: (ctx) => _seen.add(ctx.place),
            ),
          ),
      ],
    );

PlaceActionsHarness _place(WidgetTester tester) =>
    ScreenHarness(tester).first(PlaceActionsHarness.kind);

void main() {
  setUp(() {
    _seen.clear();
    _now = _post;
  });

  testWidgets('the actions in the order of the modules, the key of the place '
      'on the first; a press runs it with the copy of the place', (
    tester,
  ) async {
    await _pump(tester, [
      _module('a', ['one']),
      _module('b', ['two']),
    ]);
    final place = _place(tester);
    expect(place.labels, ['Дія one (Alt+Enter)', 'Дія two']);
    await place.button('post', 'two').tap();
    expect(_seen, [same(_post)]);
  });

  testWidgets('icons: the label and the key are the tooltip', (tester) async {
    await _pump(tester, [
      _module('a', ['one']),
    ], look: PlaceLook.icon);
    final icon = _place(tester).button('post', 'one');
    expect(icon.tooltip, 'Дія one (Alt+Enter)');
    await icon.tap();
    expect(_seen, hasLength(1));
  });

  testWidgets('an action its module does not offer here is not drawn; '
      'nothing to draw takes no room', (tester) async {
    await _pump(tester, [
      _module('a', ['one'], hidden: true),
    ]);
    final place = _place(tester);
    expect(place.labels, isEmpty);
    expect(place.size, Size.zero);
  });

  testWidgets('the place is read again at the press: the action gets it as '
      'it is then, not as of the last frame; gone — nothing runs', (
    tester,
  ) async {
    await _pump(tester, [
      _module('a', ['one']),
    ]);
    final place = _place(tester);
    // The form changed and has not been built since.
    const changed = PostPlace(
      type: 'trade.sales_invoice',
      id: 'doc-1',
      posted: false,
      unsaved: true,
      deletionMark: false,
      version: 3,
    );
    _now = changed;
    await place.button('post', 'one').tap();
    expect(_seen, [same(changed)]);
    _now = null;
    await place.button('post', 'one').tap();
    expect(_seen, hasLength(1));
  });
}
