/// The Ukrainian (ЙЦУКЕН) letter on each key of a Latin layout, so that a code
/// typed in the wrong layout («h» for «р») is still read.
const _layout = {
  'q': 'й', 'w': 'ц', 'e': 'у', 'r': 'к', 't': 'е', 'y': 'н', 'u': 'г', //
  'i': 'ш', 'o': 'щ', 'p': 'з', '[': 'х', ']': 'ї', 'a': 'ф', 's': 'і', //
  'd': 'в', 'f': 'а', 'g': 'п', 'h': 'р', 'j': 'о', 'k': 'л', 'l': 'д', //
  ';': 'ж', "'": 'є', 'z': 'я', 'x': 'ч', 'c': 'с', 'v': 'м', 'b': 'и', //
  'n': 'т', 'm': 'ь',
};

final _latin = RegExp(
  r'^[a-z\[\];'
  "'"
  r']+$',
);

/// Converts [text], typed with the Latin layout on instead of the Ukrainian
/// one, to the Ukrainian letters («ny» → «тн»); `null` if [text] does not
/// consist of Latin-layout keys only.
String? fromLatinLayout(String text) {
  final lower = text.toLowerCase();
  if (!_latin.hasMatch(lower)) return null;
  return [for (final ch in lower.split('')) _layout[ch] ?? ch].join();
}
