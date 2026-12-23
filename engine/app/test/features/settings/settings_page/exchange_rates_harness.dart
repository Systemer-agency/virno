// Harness of «Курси валют» (`ExchangeRatesView`): the currency switch, the
// rate in force, the stale-rate warning, the new rate, the import of a file
// of the НБУ and the list.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/exchange_rates_view.dart';

import '../../../harness_core/harness.dart';

class ExchangeRatesViewHarness extends Harness {
  ExchangeRatesViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ExchangeRatesViewHarness>(
    'курси валют',
    _isView,
    ExchangeRatesViewHarness.new,
  );

  static bool _isView(Widget w) => w is ExchangeRatesView;

  /// The currencies (`rates-currency`).
  AppSegmentedHarness get currency =>
      byKey(AppSegmentedHarness.kind, const Key('rates-currency'));

  /// «Курс на …» (`rates-current`).
  WidgetHarness get current =>
      byKey(WidgetHarness.kind, const Key('rates-current'));

  /// The stale-rate warning (`rates-warning`).
  NoticeBannerHarness get warning =>
      byKey(NoticeBannerHarness.kind, const Key('rates-warning'));

  /// «Діє з» of the new rate (the field `date`).
  FieldHarness get date => field('date');

  /// «Курс, грн за 1 …» (the field `rate`).
  FieldHarness get rate => field('rate');

  /// «Встановити курс (Ctrl+Enter)» (the action `setRate`).
  ButtonHarness get saveButton => button(const Key('action-setRate'));

  /// «Завантажити з файлу НБУ» (the action `importRates`).
  ButtonHarness get importButton => button(const Key('action-importRates'));

  DenseTableHarness get table => first(DenseTableHarness.kind);

  /// Types [value] into the rate and clicks «Встановити курс».
  Future<void> setRate(String value) async {
    await rate.enterText(value);
    await saveButton.tap();
  }
}
