/// Agreement of a Ukrainian noun with the number before it. The client applies
/// this one rule to every text an accountant reads, the same as the server's
/// `kernel::words`: «1 закритий місяць», «22 закриті місяці», «25 закритих
/// місяців».
///
/// After 1 and numbers ending in 1 (21, 101, not 11, 111) use [one]. After 2,
/// 3, 4 and numbers ending in them (22–24, not 12–14) use [few], with any
/// adjective also in the nominative plural («два закриті місяці»). After 0,
/// 5–20 and the rest use [many].
library;

/// The form of a noun (or of «adjective + noun») after the number [n].
String pluralForm(int n, String one, String few, String many) {
  final abs = n.abs();
  final h = abs % 100;
  if (h >= 11 && h <= 14) return many;
  return switch (abs % 10) {
    1 => one,
    2 || 3 || 4 => few,
    _ => many,
  };
}

/// The number and the noun agreed with it: `counted(22, 'закритий місяць',
/// 'закриті місяці', 'закритих місяців')` → «22 закриті місяці».
String counted(int n, String one, String few, String many) =>
    '$n ${pluralForm(n, one, few, many)}';
