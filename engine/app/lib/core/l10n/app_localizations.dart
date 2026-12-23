import 'package:cupertino_ui/cupertino_ui.dart'
    show
        CupertinoLocalizationUk,
        CupertinoLocalizations,
        GlobalCupertinoLocalizations;
import 'package:flutter/foundation.dart' show SynchronousFuture;
import 'package:flutter/widgets.dart';
import 'package:intl/intl.dart' as intl;
import 'package:material_ui/material_ui.dart'
    show
        GlobalMaterialLocalizations,
        MaterialLocalizationUk,
        MaterialLocalizations;

/// The Flutter strings the app shows (the menu of a text field or of the help,
/// the date picker): Flutter's own Ukrainian, with the app's own wording taking
/// precedence. Every `MaterialApp` of the app uses these delegates (`OblikApp`,
/// and the test hosts too).
///
/// - «Виділити все» for the item that selects the whole text, as Windows words
///   it in Ukrainian. Flutter says «Вибрати всі» (Material: Linux, Windows) and
///   «Вибрати все» (Cupertino: a Mac, the help).
///
/// A delegate of a given type goes before Flutter's one, because
/// `Localizations` takes the first delegate of each type.
const List<LocalizationsDelegate<Object?>> appLocalizationsDelegates = [
  _MaterialWordsDelegate(),
  _CupertinoWordsDelegate(),
  ...GlobalMaterialLocalizations.delegates,
];

/// The «select all» item in the menu of a text field and of the help.
const selectAllWords = 'Виділити все';

class _MaterialWords extends MaterialLocalizationUk {
  _MaterialWords({
    required super.fullYearFormat,
    required super.compactDateFormat,
    required super.shortDateFormat,
    required super.mediumDateFormat,
    required super.longDateFormat,
    required super.yearMonthFormat,
    required super.shortMonthDayFormat,
    required super.decimalFormat,
    required super.twoDigitZeroPaddedFormat,
  });

  @override
  String get selectAllButtonLabel => selectAllWords;
}

class _CupertinoWords extends CupertinoLocalizationUk {
  _CupertinoWords({
    required super.fullYearFormat,
    required super.dayFormat,
    required super.weekdayFormat,
    required super.mediumDateFormat,
    required super.singleDigitHourFormat,
    required super.singleDigitMinuteFormat,
    required super.doubleDigitMinuteFormat,
    required super.singleDigitSecondFormat,
    required super.decimalFormat,
  });

  @override
  String get selectAllButtonLabel => selectAllWords;
}

/// The locale of `intl` as Flutter's delegates pick it: the full name, the
/// language, or the default.
String? _intlLocale(Locale locale, bool Function(String) exists) {
  final full = intl.Intl.canonicalizedLocale(locale.toString());
  if (exists(full)) return full;
  if (exists(locale.languageCode)) return locale.languageCode;
  return null;
}

class _MaterialWordsDelegate
    extends LocalizationsDelegate<MaterialLocalizations> {
  const _MaterialWordsDelegate();

  @override
  bool isSupported(Locale locale) => locale.languageCode == 'uk';

  @override
  Future<MaterialLocalizations> load(Locale locale) {
    // Flutter's delegate loads the dates of `intl` first; the formats are
    // the ones it builds (`_MaterialLocalizationsDelegate.load`)
    GlobalMaterialLocalizations.delegate.load(locale);
    final d = _intlLocale(locale, intl.DateFormat.localeExists);
    final n = _intlLocale(locale, intl.NumberFormat.localeExists);
    return SynchronousFuture(
      _MaterialWords(
        fullYearFormat: intl.DateFormat.y(d),
        compactDateFormat: intl.DateFormat.yMd(d),
        shortDateFormat: intl.DateFormat.yMMMd(d),
        mediumDateFormat: intl.DateFormat.MMMEd(d),
        longDateFormat: intl.DateFormat.yMMMMEEEEd(d),
        yearMonthFormat: intl.DateFormat.yMMMM(d),
        shortMonthDayFormat: intl.DateFormat.MMMd(d),
        decimalFormat: intl.NumberFormat.decimalPattern(n),
        twoDigitZeroPaddedFormat: intl.NumberFormat('00', n),
      ),
    );
  }

  @override
  bool shouldReload(_MaterialWordsDelegate old) => false;
}

class _CupertinoWordsDelegate
    extends LocalizationsDelegate<CupertinoLocalizations> {
  const _CupertinoWordsDelegate();

  @override
  bool isSupported(Locale locale) => locale.languageCode == 'uk';

  @override
  Future<CupertinoLocalizations> load(Locale locale) {
    GlobalCupertinoLocalizations.delegate.load(locale);
    final d = _intlLocale(locale, intl.DateFormat.localeExists);
    return SynchronousFuture(
      _CupertinoWords(
        fullYearFormat: intl.DateFormat.y(d),
        dayFormat: intl.DateFormat.d(d),
        weekdayFormat: intl.DateFormat.E(d),
        mediumDateFormat: intl.DateFormat.MMMEd(d),
        singleDigitHourFormat: intl.DateFormat('HH', d),
        singleDigitMinuteFormat: intl.DateFormat.m(d),
        doubleDigitMinuteFormat: intl.DateFormat('mm', d),
        singleDigitSecondFormat: intl.DateFormat.s(d),
        decimalFormat: intl.NumberFormat.decimalPattern(d),
      ),
    );
  }

  @override
  bool shouldReload(_CupertinoWordsDelegate old) => false;
}
