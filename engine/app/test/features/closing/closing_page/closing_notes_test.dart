// Tests «Закриття періоду» after a program update: the month tiles do not cut
// off their state in windows of 1100 and 1280 px, a month «Потребує
// перезакриття» says what changed (a norm, the accountant's own version of a
// norm, or the data after the closing) instead of «Є зміни після закриття» for
// every one, and a month the program left open says why.
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart' show StatusTone;

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import '../closing_fixtures.dart';
import 'closing_page_harness.dart';

const _own =
    'Змінилося значення норми «Мінімальна заробітна плата (місячна)», яку '
    'брали розрахунки місяця, а норма має власні версії бухгалтера: '
    'перевірте її в «Налаштування → Норми законодавства» і перезакрийте '
    'місяць';

const _left =
    'норма «Мінімальна заробітна плата (місячна)», яку брали розрахунки за '
    'жовтень 2026, має власні версії бухгалтера. Програма перезакрила '
    'місяці по вересень 2026 включно, а жовтень 2026 і пізніші лишила '
    'відкритими: перевірте їх і закрийте в «Закритті періоду»';

JsonMap _noted(String period, String status, String short, String text) => {
  ...monthJson(period, status),
  'note': {'short': short, 'text': text},
};

/// January and February are «Потребує перезакриття» because of a built-in norm,
/// March because of the accountant's own version of a norm, April because of
/// the data; October and later are left open by the program.
JsonMap _status() => {
  'months': [
    for (final m in ['2026-01', '2026-02'])
      _noted(
        m,
        'NEEDS_RECLOSE',
        'Змінилася норма',
        'Змінилося значення норми «Індекс споживчих цін», яку брали '
            'розрахунки місяця (оновлення програми): перезакрийте місяць',
      ),
    _noted('2026-03', 'NEEDS_RECLOSE', 'Власна версія норми', _own),
    _noted(
      '2026-04',
      'NEEDS_RECLOSE',
      'Є зміни після закриття',
      'Після закриття змінено дані місяця (документи, курси, облікова '
          'політика): перезакрийте місяць',
    ),
    for (final m in ['2026-05', '2026-06', '2026-07', '2026-08', '2026-09'])
      monthJson(m, 'NEEDS_RECLOSE'),
    for (final m in ['2026-10', '2026-11', '2026-12'])
      _noted(m, 'OPEN', 'Лишено бухгалтерові', _left),
  ],
};

/// The widths of the tiles are the point: the real font of the app, not the
/// square glyphs of the test font.
Future<void> _loadAppFont() async {
  final loader = FontLoader(AppTheme.fontFamily);
  for (final f in ['Regular', 'Medium', 'SemiBold', 'Bold']) {
    final bytes = File('assets/fonts/InterTight-$f.ttf').readAsBytesSync();
    loader.addFont(Future.value(ByteData.sublistView(bytes)));
  }
  await loader.load();
}

void main() {
  setUpAll(_loadAppFont);
  for (final window in const [Size(1100, 700), Size(1280, 700)]) {
    testWidgets('${window.width.toInt()}×${window.height.toInt()}: the tiles '
        'show their whole state and what changed', (tester) async {
      final app = await pumpApp(
        tester,
        closingRpc(status: _status(), today: '2026-11-25'),
        location: '/closing',
        window: window,
      );
      final closing = app.harness(ClosingPageHarness.kind);
      for (var m = 1; m <= 12; m++) {
        final period = '2026-${m.toString().padLeft(2, '0')}';
        expect(closing.monthCutTexts(period), isEmpty, reason: period);
      }
      expect(closing.month('2026-01'), showsText('Потребує перезакриття'));
      expect(closing.month('2026-01'), showsText('Змінилася норма'));
      expect(closing.month('2026-03'), showsText('Власна версія норми'));
      expect(closing.month('2026-04'), showsText('Є зміни після закриття'));
      // A month without a note, as an older server sends it, keeps the general
      // text.
      expect(closing.month('2026-05'), showsText('Є зміни після закриття'));
      expect(closing.month('2026-10'), showsText('Лишено бухгалтерові'));
      // The working period (March): the reason and what to do, whole.
      expect(closing.monthNote.message, _own);
      expect(closing.monthNote.tone, StatusTone.warning);
      expect(closing.monthNote.messageCut, isFalse);
      await closing.selectMonth('2026-10');
      await closing.settle();
      expect(closing.monthNote.message, _left);
      await closing.selectMonth('2026-05');
      await closing.settle();
      expect(closing.monthNote, isNotShown);
    });
  }
}
