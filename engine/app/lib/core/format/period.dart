/// Calendar month `YYYY-MM` — the working period of the accountant.
class Period implements Comparable<Period> {
  Period(this.year, this.month) {
    if (month < 1 || month > 12) {
      throw RangeError.range(month, 1, 12, 'month');
    }
  }

  factory Period.ofDate(DateTime date) => Period(date.year, date.month);

  static final _re = RegExp(r'^(\d{4})-(\d{2})$');

  static Period parse(String value) {
    final p = tryParse(value);
    if (p == null) throw FormatException('Некоректний період: «$value»');
    return p;
  }

  static Period? tryParse(String? value) {
    if (value == null) return null;
    final m = _re.firstMatch(value.trim());
    if (m == null) return null;
    final month = int.parse(m.group(2)!);
    if (month < 1 || month > 12) return null;
    return Period(int.parse(m.group(1)!), month);
  }

  final int year;
  final int month;

  static const monthNames = [
    'Січень',
    'Лютий',
    'Березень',
    'Квітень',
    'Травень',
    'Червень',
    'Липень',
    'Серпень',
    'Вересень',
    'Жовтень',
    'Листопад',
    'Грудень',
  ];

  Period next() => month == 12 ? Period(year + 1, 1) : Period(year, month + 1);
  Period previous() =>
      month == 1 ? Period(year - 1, 12) : Period(year, month - 1);

  DateTime get firstDay => DateTime(year, month);
  DateTime get lastDay => DateTime(year, month + 1, 0);

  static String _two(int v) => v.toString().padLeft(2, '0');

  /// `YYYY-MM-01`.
  String get fromIso => '$year-${_two(month)}-01';

  /// Last day of month, `YYYY-MM-DD`.
  String get toIso => '$year-${_two(month)}-${_two(lastDay.day)}';

  /// `Березень 2026`.
  String get label => '${monthNames[month - 1]} $year';

  /// Wire form `YYYY-MM`.
  @override
  String toString() => '$year-${_two(month)}';

  @override
  int compareTo(Period other) => year != other.year
      ? year.compareTo(other.year)
      : month.compareTo(other.month);

  @override
  bool operator ==(Object other) =>
      other is Period && other.year == year && other.month == month;

  @override
  int get hashCode => Object.hash(year, month);
}
