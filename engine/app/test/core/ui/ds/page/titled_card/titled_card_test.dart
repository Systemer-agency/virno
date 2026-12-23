import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

Future<void> _pump(WidgetTester tester, Widget child) {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(body: child),
    ),
  );
}

void main() {
  group('TitledCard', () {
    testWidgets('one title role, the icon, the commands and the key', (
      tester,
    ) async {
      var opened = 0;
      await _pump(
        tester,
        ListView(
          children: [
            TitledCard(
              key: const Key('card'),
              title: 'Організація',
              icon: Icons.business_outlined,
              actions: [
                ToolbarIconButton(
                  key: const Key('card-open'),
                  tooltip: 'Відкрити',
                  dense: true,
                  icon: Icons.open_in_new,
                  onPressed: () => opened++,
                ),
              ],
              child: const Text('Зміст', key: Key('card-body')),
            ),
            const SectionTitle('Форми', key: Key('section')),
            const SectionTitle.minor('Таблиця', key: Key('minor')),
            TitledCard.expandable(
              key: const Key('form'),
              title: 'Баланс',
              subtitle: 'видання 2025',
              child: const Text('Рядки форми'),
            ),
            TitledCard(
              key: const Key('hit'),
              title: 'ПДВ',
              onTap: () => opened += 10,
              child: const Text('Уривок'),
            ),
          ],
        ),
      );
      final screen = ScreenHarness(tester);
      final card = screen.byKey(TitledCardHarness.kind, const Key('card'));
      final form = screen.byKey(TitledCardHarness.kind, const Key('form'));
      final context = card.element;
      TextStyle styleOf(String text) => screen.ownStyleOf(text)!;
      expect(styleOf('Організація'), DsText.title(context));
      expect(styleOf('Форми'), DsText.title(context));
      expect(styleOf('Баланс'), DsText.title(context));
      expect(styleOf('Таблиця'), DsText.strong(context));
      expect(screen.iconOf(Icons.business_outlined).size, DsSize.iconMd);

      // The body sits under the title in the card padding.
      final body = screen.box(const Key('card-body')).rect;
      expect(body.left - card.rect.left, TitledCard.bodyPadding.left);
      expect(screen.countOfType<Card>(), 3);

      await screen.button(const Key('card-open')).tap();
      expect(opened, 1);
      await screen.byKey(TitledCardHarness.kind, const Key('hit')).body.tap();
      expect(opened, 11);

      expect(screen, hidesText('Рядки форми'));
      expect(screen, showsText('видання 2025'));
      await form.toggle();
      expect(screen, showsText('Рядки форми'));
    });
  });

  // The login screen card is headed by the program's logo: the mark takes the
  // place of the title text, the commands keep their position, and a screen
  // reader hears the title.
  testWidgets('a mark in place of the title text', (tester) async {
    final handle = tester.ensureSemantics();
    await _pump(
      tester,
      Column(
        children: [
          TitledCard(
            key: const Key('card'),
            title: 'chekchek',
            mark: const BrandLogo(height: 40),
            actions: [
              ToolbarIconButton(
                key: const Key('card-report'),
                tooltip: 'Повідомити про проблему',
                dense: true,
                icon: Icons.bug_report_outlined,
                onPressed: () {},
              ),
            ],
            child: const Text('Форма входу'),
          ),
        ],
      ),
    );
    final screen = ScreenHarness(tester);
    final card = screen.byKey(TitledCardHarness.kind, const Key('card'));
    final logo = card.heading.first(BrandLogoHarness.kind);
    expect(logo.size.height, 40);
    expect(card, hidesText('chekchek'));
    // The card's semantics node reads the title first, then the body.
    expect(logo.semanticsLabel, startsWith('chekchek\n'));
    final report = card.heading.byKey(
      ToolbarIconButtonHarness.kind,
      const Key('card-report'),
    );
    expect(report.rect.right, lessThanOrEqualTo(card.rect.right));
    expect(logo.rect.left - card.rect.left, TitledCard.titlePadding.left);
    handle.dispose();
  });

  // On a phone the title of a card in the financial statements must not be cut
  // («Форма № 2-м «Звіт про фіна…»): it wraps there, in an expandable card too.
  testWidgets('on a phone the title of a card wraps instead of «…»', (
    tester,
  ) async {
    tester.view.physicalSize = WindowSize.phone;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    const title =
        'Форма № 2-м «Звіт про фінансові результати» малого '
        'підприємства';
    await tester.pumpWidget(
      MaterialApp(
        theme: AppTheme.of(),
        home: const Scaffold(
          body: Column(
            children: [
              TitledCard(
                key: Key('card'),
                title: title,
                icon: Icons.description_outlined,
                child: Text('Тіло'),
              ),
              TitledCard.expandable(
                key: Key('expandable'),
                title: title,
                child: Text('Рядки'),
              ),
            ],
          ),
        ),
      ),
    );
    final screen = ScreenHarness(tester);
    for (final key in const [Key('card'), Key('expandable')]) {
      final card = screen.byKey(TitledCardHarness.kind, key);
      expect(card.heading.text, title);
      expect(card.heading.isCut, isFalse, reason: '$key');
      expect(card.heading.textHeight, greaterThan(30), reason: '$key');
    }
  });
}
