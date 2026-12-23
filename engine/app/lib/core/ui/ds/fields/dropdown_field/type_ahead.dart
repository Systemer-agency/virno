import '../../../../format/search_text.dart';

/// Picks a variant of a list by typing its first letters, as BAS and system
/// lists do: letters typed within [window] of each other form one prefix, and
/// repeating one letter cycles through the variants that start with it. The
/// same rule applies to the list of a field ([DsDropdownField]) and to an enum
/// cell of a table part («7» in «Ставка ПДВ» of a row chooses the rate).
class TypeAhead {
  TypeAhead({this.window = const Duration(milliseconds: 1000)});

  /// How long after a letter the next one continues the prefix.
  final Duration window;

  String _typed = '';
  DateTime _typedAt = DateTime.fromMillisecondsSinceEpoch(0);

  /// The typed prefix (folded), empty after [window].
  String get typed => typing ? _typed : '';

  /// The last letter came within [window].
  bool get typing =>
      _typed.isNotEmpty && DateTime.now().difference(_typedAt) <= window;

  /// Forgets what was typed (the list closed, the cell changed).
  void reset() => _typed = '';

  /// Adds the typed [ch] and returns the index of the next of [labels] that
  /// starts with what is typed, searching from [current] (a new prefix may stay
  /// on it; a repeated letter moves past it). [canPick] skips a disabled
  /// variant. `null` if none starts so.
  int? match(
    String ch,
    List<String> labels, {
    required int current,
    bool Function(int i)? canPick,
  }) {
    final now = DateTime.now();
    if (now.difference(_typedAt) > window) _typed = '';
    _typedAt = now;
    _typed += searchFold(ch);
    final same = _typed.split('').every((c) => c == _typed[0]);
    final prefix = same ? _typed[0] : _typed;
    final n = labels.length;
    if (n == 0) return null;
    final start = same ? current + 1 : (current < 0 ? 0 : current);
    for (var k = 0; k < n; k++) {
      final i = (start + k) % n;
      if ((canPick?.call(i) ?? true) &&
          searchFold(labels[i]).startsWith(prefix)) {
        return i;
      }
    }
    return null;
  }
}
