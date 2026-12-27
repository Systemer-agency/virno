import 'package:flutter/widgets.dart';
import 'package:oblik/features/helper/helper_avatar/helper_avatar.dart';
import 'package:oblik/features/helper/helper_corner/helper_corner.dart';

import '../../../harness_core/harness.dart';
import '../helper_avatar/helper_avatar_harness.dart';

/// `HelperCorner`: the character at the edge of the page and what it says.
class HelperCornerHarness extends Harness {
  HelperCornerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<HelperCornerHarness>(
    'помічник біля краю сторінки',
    _isCorner,
    HelperCornerHarness.new,
  );

  static bool _isCorner(Widget w) => w is HelperCorner;

  static const _key = Key('helper-corner');

  WidgetHarness get character => byKey(WidgetHarness.kind, _key);

  /// It is on the page (not hidden, and the panel is closed).
  bool get isThere => has(HelperAvatarHarness.kind);

  AvatarMood get mood => first(HelperAvatarHarness.kind).mood;

  /// How much of it is seen past the edge of the page.
  double get seen => rect.right - character.rect.left;

  /// Its middle, from the top of the page.
  double get height => character.center.dy - rect.top;

  /// Drags it up (below zero) or down.
  Future<void> dragCharacter(double by) async {
    await tester.drag(character.root, Offset(0, by));
    await settle();
  }

  // ---- what it says

  /// The sentence in the bubble; `null` when it says nothing.
  String? get hint => _text('helper-hint');
  String? get detail => _text('helper-hint-detail');

  String? _text(String key) =>
      all(WidgetHarness.kind)
          .where((w) => w.element.widget.key == Key(key))
          .map((w) => w.value)
          .firstOrNull;

  Rect get bubble => byKey(WidgetHarness.kind, const Key('helper-hint')).rect;

  ButtonHarness get actButton => _button('helper-hint-act');
  ButtonHarness get laterButton => _button('helper-hint-later');
  ButtonHarness get muteButton => _button('helper-hint-mute');

  ButtonHarness _button(String key) => byKey(ButtonHarness.kind, Key(key));

  // ---- its menu

  /// The right button on the character, then the entry [id].
  Future<void> chooseInMenu(String id) async {
    await character.rightClick();
    await screen.first(ActionMenuHarness.kind).chooseExtra(id);
  }

  // ---- the passing of time

  /// The person presses nothing for one [HelperCorner.pause] after a spell of
  /// work: the moment the helper speaks.
  Future<void> waitForPause() async {
    await pump(HelperCorner.pause);
    await pump(HelperCorner.pause);
    await settle();
  }
}
