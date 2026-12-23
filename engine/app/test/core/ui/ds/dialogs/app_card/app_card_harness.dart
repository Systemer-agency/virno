import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `AppCard`, the container of a card opened from a reference field: a
/// dialog of the cascade with the path in its header and the standard button
/// row.
class AppCardHarness extends Harness {
  AppCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AppCardHarness>(
    'контейнер вкладеної картки',
    _isCard,
    AppCardHarness.new,
  );

  static bool _isCard(Widget w) => w is AppCard;

  AppCard get _card => widgetAs<AppCard>();

  /// The card itself: «Контрагент: створення».
  String get title => _card.title;

  /// The whole path passed to the container: the page, the cards under this one
  /// and the card itself. It is the tooltip of the header, which shows as much
  /// of the path's end as fits.
  String get path => _pathTip.widgetAs<Tooltip>().message ?? '';

  /// The box of the path in the header as it is laid out.
  Rect get headerRect => _pathTip.rect;

  /// The header as shown: the path, without its beginning when it does not
  /// fit.
  String get header => _pathTip.text;

  /// The tooltip of the path: not the one of a button («Назад» of a page).
  WidgetHarness get _pathTip => where(
    WidgetHarness.ofType<Tooltip>(),
    (t) => t.element.findAncestorWidgetOfExactType<IconButton>() == null,
    what: 'шлях у заголовку',
  );

  /// Whether the card reports unsaved changes (« *» in the header).
  bool get isChanged => _card.changed;

  /// The card size requested from the container.
  CardSize get cardSize => _card.size;

  /// The box of the card on the screen (the surface of its `Dialog`).
  Rect get box => first(WidgetHarness.ofType<Material>()).rect;

  /// «Скасувати», the first button of the row.
  ButtonHarness get cancelButton => where(
    ButtonHarness.kind,
    (b) => b.label == 'Скасувати',
    what: '«Скасувати»',
  );

  /// «Назад» on top of a card that is a page of a phone: the close button, its
  /// label the tooltip.
  ButtonHarness get backButton => where(
    ButtonHarness.kind,
    (b) => b.look == ButtonLook.icon && b.tooltip == _card.closeLabel,
    what: '«Назад»',
  );

  /// Whether the card is a page over the whole window (a phone).
  bool get isPage {
    final view = tester.view;
    return box == Offset.zero & (view.physicalSize / view.devicePixelRatio);
  }

  /// The close icon of the header (Esc).
  WidgetHarness get closeButton =>
      byKey(WidgetHarness.kind, const Key('card-close'));

  /// Whether the semantics tree has a node with the identifier [id]
  /// (`dialog:card:<type>`); the test turns semantics on.
  bool inSemanticsTree(String id) =>
      find.bySemanticsIdentifier(id).evaluate().isNotEmpty;
}

/// The containers of nested cards on the screen.
extension AppCardLookup on Harness {
  /// The top-most container.
  AppCardHarness get appCard => screen.last(AppCardHarness.kind);

  /// Every container, the lowest first.
  List<AppCardHarness> get appCards => screen.all(AppCardHarness.kind);
}
