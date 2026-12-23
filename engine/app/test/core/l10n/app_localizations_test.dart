// Flutter's own words that the app shows
// (`lib/core/l10n/app_localizations.dart`): «Виділити все» in the menu of a
// text field and of the help, on every system; everything else is Flutter's
// Ukrainian.
import 'package:cupertino_ui/cupertino_ui.dart'
    show CupertinoLocalizations, GlobalCupertinoLocalizations;
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/l10n/app_localizations.dart';

import '../../harness_core/harness.dart';
import '../../support/dialog_host.dart';

void main() {
  const uk = Locale('uk', 'UA');

  Future<T> own<T>() => appLocalizationsDelegates
      .whereType<LocalizationsDelegate<T>>()
      .first
      .load(uk);

  test('«Виділити все»; the other words, the dates and the numbers are '
      "Flutter's", () async {
    await initializeDateFormatting('uk_UA');
    final m = await own<MaterialLocalizations>();
    final mBase = await GlobalMaterialLocalizations.delegate.load(uk);
    expect(m.selectAllButtonLabel, 'Виділити все');
    expect(
      [m.cutButtonLabel, m.copyButtonLabel, m.pasteButtonLabel],
      ['Вирізати', 'Копіювати', 'Вставити'],
    );
    final day = DateTime(2026, 12, 3);
    String material(MaterialLocalizations l) => [
      l.formatYear(day),
      l.formatCompactDate(day),
      l.formatShortDate(day),
      l.formatMediumDate(day),
      l.formatFullDate(day),
      l.formatMonthYear(day),
      l.formatShortMonthDay(day),
      l.formatDecimal(1234567),
      l.formatHour(const TimeOfDay(hour: 7, minute: 5)),
      l.formatMinute(const TimeOfDay(hour: 7, minute: 5)),
      l.okButtonLabel,
    ].join(' | ');
    expect(material(m), material(mBase));

    final c = await own<CupertinoLocalizations>();
    final cBase = await GlobalCupertinoLocalizations.delegate.load(uk);
    expect(c.selectAllButtonLabel, 'Виділити все');
    String cupertino(CupertinoLocalizations l) => [
      l.cutButtonLabel,
      l.copyButtonLabel,
      l.pasteButtonLabel,
      l.datePickerYear(2026),
      l.datePickerMonth(12),
      l.datePickerDayOfMonth(3, 4),
      l.datePickerMediumDate(day),
      l.datePickerHour(7),
      l.datePickerMinute(5),
    ].join(' | ');
    expect(cupertino(c), cupertino(cBase));
  });

  testWidgets('the menu of a text field (Linux, Windows): «Виділити все»', (
    tester,
  ) async {
    final text = TextEditingController(text: 'Сума');
    addTearDown(text.dispose);
    await pumpHost(
      tester,
      SizedBox(width: 300, child: TextField(controller: text)),
    );
    final screen = ScreenHarness(tester);
    await screen.first(WidgetHarness.ofType<TextField>()).rightClick();
    expect(screen.hasText('Виділити все'), isTrue);
    expect(screen.hasText('Вибрати всі'), isFalse);
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

  testWidgets(
    'the menu of the text of the help on a Mac: «Копіювати», «Виділити все»',
    (tester) async {
      await pumpHost(
        tester,
        const SelectionArea(child: Text('Довідка про облік')),
      );
      final screen = ScreenHarness(tester);
      await screen.first(WidgetHarness.ofType<Text>()).rightClick();
      expect(screen.hasText('Копіювати'), isTrue);
      expect(screen.hasText('Виділити все'), isTrue);
      expect(screen.hasText('Вибрати все'), isFalse);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );
}
