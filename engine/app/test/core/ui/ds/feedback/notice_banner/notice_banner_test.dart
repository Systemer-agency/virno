// Guards the design system's states, banners and statuses («Стани, банери,
// статуси»): every banner has one shape and the colours of its tone, a status
// badge shows the same tone as an icon with or without its label, snack bars
// take the colours of their tone, and the compact loading state keeps its
// block's height.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/error_view/error_view.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

Future<void> _pump(WidgetTester tester, Widget child, {ThemeData? theme}) {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return tester.pumpWidget(
    MaterialApp(
      theme: theme ?? AppTheme.of(),
      home: Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(width: 900, child: child),
        ),
      ),
    ),
  );
}

NoticeBannerHarness _banner(WidgetTester tester, Key key) =>
    ScreenHarness(tester).byKey(NoticeBannerHarness.kind, key);

void main() {
  group('NoticeBanner', () {
    // Runs for every theme of the client.
    for (final variant in AppThemeVariant.values) {
      final theme = AppTheme.of(variant);
      final name = variant.name;
      testWidgets('takes the colours of its tone ($name)', (tester) async {
        await _pump(
          tester,
          Column(
            children: [
              for (final tone in StatusTone.values)
                NoticeBanner(
                  key: Key('banner-${tone.name}'),
                  tone: tone,
                  text: 'Банер ${tone.name}',
                ),
            ],
          ),
          theme: theme,
        );
        for (final tone in StatusTone.values) {
          final banner = _banner(tester, Key('banner-${tone.name}'));
          final scheme = banner.colorScheme;
          expect(banner.material.color, scheme.toneContainer(tone));
          expect(banner.backgroundColor, scheme.toneContainer(tone));
          final text = banner.ownStyleOf('Банер ${tone.name}');
          expect(text?.color, scheme.onToneContainer(tone));
          final icon = banner.singleIcon;
          expect(icon.color, scheme.onToneContainer(tone));
          expect(icon.icon, noticeIconOf(tone));
        }
      });
    }

    // A server error for one field carries its text both as the message and as
    // the field message, so the banner must not show it twice (the second time
    // as «• …»).
    testWidgets('an error banner shows a field message equal to the message '
        'once, repeated field messages once', (tester) async {
      const error = RpcException(
        code: RpcErrorCode.validation,
        message: 'Не заповнено поле «Склад»',
        data: {
          'kind': 'VALIDATION',
          'messages': [
            {'field': 'warehouse', 'message': 'Не заповнено поле «Склад».'},
            {'field': 'goods[0].qty', 'message': 'Вкажіть кількість'},
            {'field': 'goods[1].qty', 'message': 'Вкажіть кількість'},
          ],
        },
      );
      await _pump(tester, ErrorBanner(error: error, onClose: () {}));
      final screen = ScreenHarness(tester);
      expect(screen, showsText('Не заповнено поле «Склад»'));
      expect(screen, hidesTextContaining('• Не заповнено'));
      expect(screen, showsText('• Вкажіть кількість'));
      expect(
        errorSnackText(error),
        'Не заповнено поле «Склад»: Вкажіть кількість',
      );
    });

    // The strip of a 1001 rejection over a document form must show the whole
    // message, including the dates at its end: on a narrow window it wraps and
    // the strip grows, and nothing is cut.
    testWidgets('a long message of an error strip wraps, nothing is cut', (
      tester,
    ) async {
      const text =
          '«Акт виконаних робіт (ЦПД, гіг-контракт) АЦ-000008 від '
          '30.11.2026» ще не складено на дату виплати 29.11.2026: виплата '
          'за актом — не раніше дати акта. Гроші до підписання акта — аванс '
          'за договором: введіть виплату без підстави або змініть дату';
      const error = RpcException(
        code: RpcErrorCode.validation,
        message: text,
        data: {
          'kind': 'VALIDATION',
          'messages': [
            {'field': 'date', 'message': text},
          ],
        },
      );
      for (final width in [360.0, 900.0]) {
        await _pump(
          tester,
          Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: width,
              child: ErrorBanner(
                key: const Key('long'),
                error: error,
                onClose: () {},
                strip: true,
              ),
            ),
          ),
        );
        final banner = _banner(tester, const Key('long'));
        expect(banner.message, text);
        expect(banner.messageCut, isFalse, reason: 'ширина $width');
        expect(
          banner.messageLineCount,
          greaterThan(1),
          reason: 'ширина $width',
        );
        expect(
          banner.size.height,
          greaterThan(DsNotice.lineHeight),
          reason: 'смуга росте разом з текстом, ширина $width',
        );
      }
    });

    testWidgets('one height with and without actions; strip has no radius', (
      tester,
    ) async {
      var shown = 0;
      var closed = 0;
      await _pump(
        tester,
        Column(
          children: [
            const NoticeBanner(
              key: Key('plain'),
              tone: StatusTone.info,
              text: 'Пояснення',
            ),
            NoticeBanner(
              key: const Key('actions'),
              tone: StatusTone.warning,
              strip: true,
              text: 'Увага',
              actions: [
                TextButton(
                  key: const Key('banner-action'),
                  onPressed: () => shown++,
                  child: const Text('Показати'),
                ),
              ],
              onClose: () => closed++,
              closeKey: const Key('banner-close'),
            ),
            const NoticeBanner(
              key: Key('dense'),
              tone: StatusTone.neutral,
              dense: true,
              text: 'Документ ще не записано',
            ),
          ],
        ),
      );
      final screen = ScreenHarness(tester);
      final plain = _banner(tester, const Key('plain')).size;
      final withActions = _banner(tester, const Key('actions')).size;
      expect(plain.height, withActions.height);
      expect(
        plain.height,
        DsSize.button + DsNotice.padding.vertical,
        reason: 'one padding around one content line',
      );
      final dense = _banner(tester, const Key('dense'));
      expect(dense.size.height, lessThan(plain.height));
      expect(
        _banner(tester, const Key('plain')).borderRadius,
        BorderRadius.circular(DsRadius.control),
      );
      expect(
        _banner(tester, const Key('actions')).borderRadius,
        BorderRadius.zero,
      );
      // The dense banner has caption text.
      expect(
        dense.ownStyleOf('Документ ще не записано')?.fontSize,
        DsFontSize.caption,
      );
      // The action buttons keep their keys, and they can be reached and work.
      await screen.button(const Key('banner-action')).tap();
      await screen.button(const Key('banner-close')).tap();
      expect((shown, closed), (1, 1));
    });

    // The public demo's strip over the top bar must not be thinner than the
    // bar, which would leave its field and button nearly touching its edges. A
    // bar is as high as the top bar, and its field and button keep the same
    // inset from every edge and from each other.
    testWidgets('the parts of a bar are equally apart', (tester) async {
      await _pump(
        tester,
        NoticeBanner(
          key: const Key('bar'),
          tone: StatusTone.info,
          bar: true,
          text: 'Це демо',
          actions: [
            SizedBox(
              width: 240,
              child: TextField(
                key: const Key('bar-field'),
                decoration: DsFieldStyle.bareDecoration(),
              ),
            ),
            OutlinedButton(
              key: const Key('bar-button'),
              onPressed: () {},
              child: const Text('Отримати'),
            ),
          ],
        ),
      );
      final screen = ScreenHarness(tester);
      final bar = _banner(tester, const Key('bar'));
      expect(bar.isBar, isTrue);
      expect(bar.actionsUnderMessage, isFalse);
      expect(bar.size.height, DsSize.control + DsNotice.barInset * 2);
      expect(bar.borderRadius, BorderRadius.zero);
      final fieldRect = screen
          .byKey(TextFieldHarness.kind, const Key('bar-field'))
          .rect;
      final button = screen.button(const Key('bar-button')).rect;
      const inset = DsNotice.barInset;
      expect(inset, greaterThanOrEqualTo(DsSpace.md));
      expect(fieldRect.height, DsSize.control);
      expect(button.height, DsSize.button);
      expect(fieldRect.top - bar.rect.top, inset);
      expect(bar.rect.bottom - fieldRect.bottom, inset);
      expect(button.top - bar.rect.top, inset);
      expect(bar.rect.right - button.right, inset);
      expect(button.left - fieldRect.right, inset);
    });

    // On a phone the actions took their whole width and the text broke into a
    // letter a line.
    testWidgets('actions that leave the text too little go under it; a wide '
        'banner keeps them beside the text', (tester) async {
      Widget banner(double width) => Align(
        alignment: Alignment.topLeft,
        child: SizedBox(
          width: width,
          child: NoticeBanner(
            key: const Key('closed-period'),
            tone: StatusTone.info,
            text:
                'Робочий період «Жовтень 2026» закрито (дата сервера — '
                '25.11.2026). Нові документи матимуть дату 25.11.2026.',
            actions: [
              TextButton(
                key: const Key('switch'),
                onPressed: () {},
                child: const Text('Перейти до листопада 2026'),
              ),
              TextButton(
                key: const Key('dismiss'),
                onPressed: () {},
                child: const Text('Зрозуміло'),
              ),
            ],
          ),
        ),
      );
      // The width of a page on a phone (390 less the page gutters).
      await _pump(tester, banner(358));
      final b = _banner(tester, const Key('closed-period'));
      expect(b.actionsUnderMessage, isTrue);
      expect(b.messageRect.width, greaterThanOrEqualTo(DsNotice.minTextWidth));
      expect(b.messageCut, isFalse);
      expect(b.messageLineCount, lessThan(8));
      for (final button in b.buttons) {
        expect(button.rect.right, lessThanOrEqualTo(b.rect.right));
      }

      await _pump(tester, banner(900));
      expect(b.actionsUnderMessage, isFalse);
      final text = b.messageRect;
      for (final button in b.buttons) {
        expect(button.rect.left, greaterThan(text.right));
      }
    });

    testWidgets('actions are in the Tab order after what precedes them', (
      tester,
    ) async {
      final before = FocusNode();
      addTearDown(before.dispose);
      await _pump(
        tester,
        Column(
          children: [
            TextButton(
              focusNode: before,
              onPressed: () {},
              child: const Text('←'),
            ),
            NoticeBanner(
              tone: StatusTone.info,
              text: 'Дата поза періодом',
              actions: [
                TextButton(
                  key: const Key('first'),
                  onPressed: () {},
                  child: const Text('Перейти'),
                ),
                TextButton(
                  key: const Key('second'),
                  onPressed: () {},
                  child: const Text('Залишити'),
                ),
              ],
            ),
            const TextField(key: Key('field')),
          ],
        ),
      );
      before.requestFocus();
      await tester.pump();
      final screen = ScreenHarness(tester);
      bool focused(Key key) => screen.button(key).hasFocus;
      await screen.keys.send(LogicalKeyboardKey.tab);
      await tester.pump();
      expect(focused(const Key('first')), isTrue);
      await screen.keys.send(LogicalKeyboardKey.tab);
      await tester.pump();
      expect(focused(const Key('second')), isTrue);
      await screen.keys.send(LogicalKeyboardKey.tab);
      await tester.pump();
      final field = screen.byKey(TextFieldHarness.kind, const Key('field'));
      expect(field.hasFocus, isTrue);
    });
  });

  group('NoticeBanner strong and highlight', () {
    testWidgets('strong shows the one phrase bold, the rest plain; a phrase '
        'not in the text changes nothing', (tester) async {
      await _pump(
        tester,
        const Column(
          children: [
            NoticeBanner(
              key: Key('bold'),
              tone: StatusTone.info,
              text: 'Отримайте 3 презентації на пошту — для директора',
              strong: '3 презентації на пошту',
            ),
            NoticeBanner(
              key: Key('none'),
              tone: StatusTone.info,
              text: 'Без виділення',
              strong: 'чого немає',
            ),
          ],
        ),
      );
      final bold = _banner(tester, const Key('bold'));
      expect(bold.message, 'Отримайте 3 презентації на пошту — для директора');
      expect(bold.boldParts, ['3 презентації на пошту']);
      expect(_banner(tester, const Key('none')).boldParts, isEmpty);
    });

    testWidgets('lead opens the line of the text, in the colour of the '
        'text', (tester) async {
      await _pump(
        tester,
        const NoticeBanner(
          key: Key('lead'),
          tone: StatusTone.info,
          highlight: true,
          bar: true,
          text: 'Отримайте 3 презентації на пошту',
          strong: '3 презентації на пошту',
          lead: SizedBox(width: 60, height: 12),
        ),
      );
      final banner = _banner(tester, const Key('lead'));
      final lead = banner.leadRect!;
      final line = banner.messageRect;
      expect(lead.left, closeTo(line.left, 1));
      expect(lead.center.dy, closeTo(line.center.dy, 2));
      expect(banner.boldParts, ['3 презентації на пошту']);
      final scheme = AppTheme.of().colorScheme;
      expect(banner.leadColor, scheme.onSecondaryContainer);
    });

    for (final variant in AppThemeVariant.values) {
      testWidgets('highlight takes the secondary container of the theme '
          '(${variant.name})', (tester) async {
        await _pump(
          tester,
          const NoticeBanner(
            key: Key('offer'),
            tone: StatusTone.info,
            text: 'Пропозиція',
            highlight: true,
          ),
          theme: AppTheme.of(variant),
        );
        final banner = _banner(tester, const Key('offer'));
        expect(banner.isHighlight, isTrue);
        expect(banner.backgroundColor, banner.colorScheme.secondaryContainer);
      });
    }
  });
}
