import 'package:flutter/widgets.dart';
import 'package:oblik/shell/place_actions/place_actions.dart';

import '../../harness_core/harness.dart';

/// `PlaceActions`: the buttons for the actions that modules put beside a place
/// on a form (text buttons beside the refusal, icons beside «Провести»). A
/// button is found by the id of the module's action.
class PlaceActionsHarness extends Harness {
  PlaceActionsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PlaceActionsHarness>(
    'дії біля місця',
    _isPlace,
    PlaceActionsHarness.new,
  );

  static bool _isPlace(Widget w) => w is PlaceActions;

  /// The button of the action [id] of a module at the place [place]
  /// (`refusal`, `post`): `place-<place>-<id>`.
  ButtonHarness button(String place, String id) =>
      byKey(ButtonHarness.kind, Key('place-$place-$id'));

  /// Whether the place has the button of [id].
  bool hasButton(String place, String id) =>
      keyed(Key('place-$place-$id')).evaluate().isNotEmpty;

  /// The labels of the text buttons and the tooltips of the icons, in order.
  List<String> get labels => [
    for (final b in all(ButtonHarness.kind)) b.tooltip ?? b.label,
  ];
}
