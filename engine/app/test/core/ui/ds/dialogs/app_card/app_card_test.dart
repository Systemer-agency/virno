// Tests `AppCard`, the container of a card opened from a reference field: a
// cascade of dialogs with the path in the header. The content only states its
// name and size; the placement (page, parent cards) is data.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _page = 'Надходження товарів і послуг';

Widget _card({
  List<String> parents = const [],
  CardSize size = CardSize.compact,
  String title = 'Контрагент: створення',
  String? type,
  bool changed = false,
  VoidCallback? onClose,
}) => AppCard(
  key: ValueKey('card:${parents.length}'),
  placement: CardPlacement(page: _page, parents: parents),
  title: title,
  type: type,
  changed: changed,
  size: size,
  onClose: onClose ?? () {},
  primary: DialogPrimary.button(
    onPressed: () {},
    label: const Text('Записати'),
  ),
  child: const SizedBox(height: 120, child: TextField()),
);

void main() {
  test('the path of a card is data of its placement', () {
    const placement = CardPlacement(
      page: _page,
      parents: ['Контрагент: створення'],
    );
    expect(placement.level, 1);
    expect(
      placement.pathOf('Фізична особа: створення'),
      'Надходження товарів і послуг › Контрагент: створення › '
      'Фізична особа: створення',
      reason: 'a native window takes it as the window title',
    );
  });

  testWidgets('cascade: every level stands one step down-right of the one '
      'under it, as high as its content', (tester) async {
    final screen = await pumpComponent(
      tester,
      Stack(
        children: [
          _card(changed: true),
          _card(
            parents: const ['Контрагент: створення'],
            title: 'Фізична особа: створення',
          ),
        ],
      ),
      window: const Size(1920, 1080),
    );
    final cards = screen.all(AppCardHarness.kind);
    expect(cards, hasLength(2));
    final (parent, child) = (cards[0], cards[1]);
    expect(
      child.box.topLeft - parent.box.topLeft,
      AppCard.cascadeStep,
      reason: 'the header of the parent stays in sight',
    );
    // The quick card is a medium dialog, as high as its content: not the
    // fixed 85 % of the window.
    expect(parent.box.width, DialogSize.medium.maxWidth);
    expect(parent.box.height, lessThan(300));
    expect(parent.isChanged, isTrue);
    expect(
      parent.path,
      'Надходження товарів і послуг › Контрагент: створення *',
    );
    expect(child.title, 'Фізична особа: створення');
    expect(
      child.path,
      'Надходження товарів і послуг › Контрагент: створення › '
      'Фізична особа: створення',
    );
    // A path that does not fit the header loses its beginning, never its end.
    // The test font is wide, so only the card's own title fits.
    expect(child.header, endsWith('Фізична особа: створення'));
    expect(child.header, isNot(contains('Надходження')));
  });

  testWidgets('cascade: the full card is wider, its corner stays', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      Stack(
        children: [
          _card(),
          _card(size: CardSize.full, title: 'Контрагент: створення'),
        ],
      ),
      window: const Size(1920, 1080),
    );
    final cards = screen.appCards;
    final (quick, full) = (cards[0], cards[1]);
    expect(full.cardSize, CardSize.full);
    expect(full.box.topLeft, quick.box.topLeft);
    expect(full.box.width, AppCard.wideWidth);
  });

  testWidgets('the card is in the semantics tree as `dialog:card:<type>`', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final screen = await pumpComponent(
      tester,
      _card(type: 'counterparty'),
      window: const Size(1280, 700),
    );
    expect(screen.appCard.inSemanticsTree('dialog:card:counterparty'), isTrue);
    semantics.dispose();
  });

  testWidgets('«Скасувати» and the close icon close the card', (tester) async {
    var closed = 0;
    final screen = await pumpComponent(
      tester,
      _card(onClose: () => closed++),
      window: const Size(1280, 700),
    );
    await screen.appCard.cancelButton.tap();
    await screen.appCard.closeButton.tap();
    expect(closed, 2);
  });

  group('a phone', () {
    testWidgets('every level of the cascade is a page: no step, «Назад» and '
        'the path on top, the commands at the bottom', (tester) async {
      var closed = 0;
      final screen = await pumpComponent(
        tester,
        Stack(
          children: [
            _card(changed: true),
            _card(
              parents: const ['Контрагент: створення'],
              title: 'Фізична особа: створення',
              onClose: () => closed++,
            ),
          ],
        ),
        window: WindowSize.phone,
      );
      final cards = screen.appCards;
      expect(cards, hasLength(2));
      for (final card in cards) {
        expect(card.isPage, isTrue, reason: card.title);
      }
      final top = cards[1];
      // The path stays in the header; if it does not fit, its beginning is cut.
      expect(
        top.path,
        'Надходження товарів і послуг › Контрагент: створення › '
        'Фізична особа: створення',
      );
      expect(top.header, endsWith('Фізична особа: створення'));
      final back = top.backButton;
      expect(back.rect.top, lessThan(DsPage.titleBarHeight));
      expect(back.rect.left, lessThan(DsPage.titleBarHeight));
      expect(top.closeButton, isNotShown);
      expect(
        top.where(
          ButtonHarness.kind,
          (b) => b.label == 'Скасувати',
          what: '«Скасувати» внизу',
        ),
        isNotShown,
      );
      final save = top.where(
        ButtonHarness.kind,
        (b) => b.label == 'Записати',
        what: '«Записати»',
      );
      expect(save.rect.bottom, greaterThan(WindowSize.phone.height - 80));
      expect(WindowSize.phone.width - save.rect.right, DsPage.gutter);
      await back.tap();
      expect(closed, 1);
    });

    testWidgets('a tablet keeps the cascade', (tester) async {
      final screen = await pumpComponent(
        tester,
        _card(),
        window: WindowSize.tablet,
      );
      expect(screen.appCard.isPage, isFalse);
      expect(screen.appCard.box.width, DialogSize.medium.maxWidth);
      expect(screen.appCard.cancelButton, isShown);
    });

    testWidgets('what is typed survives turning the phone', (tester) async {
      final screen = await pumpComponent(
        tester,
        _card(),
        window: WindowSize.phone,
      );
      final field = screen.appCard.first(TextFieldHarness.kind);
      await field.focus();
      await field.typeText('ТОВ «Колос»');
      for (final (window, page) in [
        (WindowSize.tabletLandscape, false),
        (WindowSize.phoneLandscape, true),
        (WindowSize.phone, true),
      ]) {
        tester.view.physicalSize = window;
        await field.settle();
        expect(screen.appCard.isPage, page, reason: '$window');
        expect(field.text, 'ТОВ «Колос»', reason: '$window');
        expect(field.hasFocus, isTrue, reason: '$window');
      }
    });
  });
}
