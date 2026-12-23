// Tests the only way the client shows the notices of a server response: one
// banner per notice, with its message, why and what to do; informational
// notices in the «info» tone; and the window for the notices of a command whose
// outcome is a snack bar.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/server_notice.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

const _noGoods = ServerNotice(
  code: 'vat.generated_without_goods',
  message: 'ПН-1 створено без товарів: у реалізації немає рядків.',
  cause: 'Підстава — оплата без відвантаження.',
  how: 'Заповніть табличну частину «Товари» податкової накладної.',
);

const _info = ServerNotice(
  code: 'vat.continuous_single_shipment',
  message: 'Постачання безперервне: одна ПН за місяць.',
);

Future<void> _pump(WidgetTester tester, Widget child) {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(width: 900, child: child),
        ),
      ),
    ),
  );
}

void main() {
  group('ServerNotices', () {
    testWidgets('a banner a notice: message, why and what to do', (
      tester,
    ) async {
      await _pump(tester, const ServerNotices([_noGoods, _info]));
      final notices = ScreenHarness(tester).first(ServerNoticesHarness.kind);
      expect(notices.codes, [
        'vat.generated_without_goods',
        'vat.continuous_single_shipment',
      ]);
      final [withAction, informational] = notices.banners;
      expect(withAction.message, _noGoods.message);
      expect(withAction.details, [_noGoods.cause, _noGoods.how]);
      expect(withAction.tone, StatusTone.warning);
      // No action of the catalogue: informational.
      expect(informational.details, isEmpty);
      expect(informational.tone, StatusTone.info);
    });

    testWidgets('an action the message already says is not repeated', (
      tester,
    ) async {
      const notice = ServerNotice(
        message:
            'Рядок 1: не зазначено код УКТЗЕД — ЄРПН відмовить у реєстрації. '
            'Заповніть код у рядку або в картці номенклатури',
        code: 'vat.product_code_missing',
        how: 'Заповніть код у рядку або в картці номенклатури',
      );
      await _pump(tester, const ServerNotices([notice]));
      final banner = ScreenHarness(tester)
          .first(ServerNoticesHarness.kind)
          .banners
          .single;
      expect(banner.details, isEmpty);
      expect(banner.tone, StatusTone.warning);
    });

    testWidgets('nothing when there are no notices', (tester) async {
      await _pump(tester, const ServerNotices([]));
      final notices = ScreenHarness(tester).first(ServerNoticesHarness.kind);
      expect(notices.banners, isEmpty);
    });

    test('a notice in one line keeps why and what to do', () {
      expect(
        _noGoods.line,
        'ПН-1 створено без товарів: у реалізації немає рядків. '
        'Підстава — оплата без відвантаження. '
        'Заповніть табличну частину «Товари» податкової накладної.',
      );
      expect(
        const ServerNotice(
          message: 'Курс не знайдено',
          how: 'Введіть курс',
        ).line,
        'Курс не знайдено. Введіть курс.',
      );
      // An action that the message already ends with is said only once.
      const ending = ServerNotice(
        message:
            'Рядок 1: не зазначено код УКТЗЕД. Заповніть код у рядку або в '
            'картці номенклатури',
        how: 'Заповніть код у рядку або в картці номенклатури.',
      );
      expect(ending.details, isEmpty);
      expect(ending.line, ending.message);
      // The message alone is the server's text, without a full stop added.
      expect(
        const ServerNotice(message: 'Курс не знайдено').line,
        'Курс не знайдено',
      );
    });
  });

  group('showServerNoticesDialog', () {
    testWidgets('shows the notices of a command and closes', (tester) async {
      await _pump(tester, const SizedBox.expand());
      final context = ScreenHarness(tester)
          .first(WidgetHarness.ofType<Scaffold>())
          .element;
      showServerNoticesDialog(
        context,
        title: 'РК 2: зареєстровано покупцем',
        notices: const [_noGoods],
      ).ignore();
      await tester.pumpAndSettle();
      final dialog = ScreenHarness(tester).serverNoticesDialog;
      expect(dialog.title, 'РК 2: зареєстровано покупцем');
      expect(dialog.notices.messages, [_noGoods.message]);
      await dialog.dismiss();
      expect(dialog.exists, isFalse);
    });

    // In a window without a field or a primary action, the focus is on
    // «Закрити», Enter presses it and Esc closes the window.
    testWidgets('the keyboard: the focus on «Закрити», Enter and Esc close', (
      tester,
    ) async {
      await _pump(tester, const SizedBox.expand());
      final context = ScreenHarness(tester)
          .first(WidgetHarness.ofType<Scaffold>())
          .element;
      for (final close in [
        HarnessKeyboard(tester).escape,
        HarnessKeyboard(tester).enter,
      ]) {
        showServerNoticesDialog(
          context,
          title: 'РК 2: зареєстровано покупцем',
          notices: const [_noGoods, _info],
        ).ignore();
        await tester.pumpAndSettle();
        final dialog = ScreenHarness(tester).serverNoticesDialog;
        expect(dialog.dismissButton.hasFocus, isTrue);
        await close();
        await tester.pumpAndSettle();
        expect(dialog.exists, isFalse);
      }
    });

    testWidgets('no window without notices', (tester) async {
      await _pump(tester, const SizedBox.expand());
      final context = ScreenHarness(tester)
          .first(WidgetHarness.ofType<Scaffold>())
          .element;
      await showServerNoticesDialog(context, title: 'Т', notices: const []);
      await tester.pumpAndSettle();
      expect(
        ScreenHarness(tester).has(ServerNoticesDialogHarness.kind),
        isFalse,
      );
    });
  });
}
