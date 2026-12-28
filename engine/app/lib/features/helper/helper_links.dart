import '../../core/json.dart';
import '../../core/models/target.dart';

/// The links of the helper. It names a screen of the program as
/// `virno:<screen>?<field>=<value>&…`, where the screen is a kind of the shared
/// schema `Target` in small letters: `virno:document?id=…`,
/// `virno:report?code=trial_balance&from=2026-03-01`. Nothing else in an answer
/// is a link: the text of a base, where anyone may write anything, reaches the
/// model, and an address from it could carry the data of the base away.
const helperScheme = 'virno';

/// The fields of a report's own; anything else in its link is a parameter of
/// it.
const _reportFields = {'code', 'run'};

/// The screen the link [href] names, or `null` if it is not a link to a screen.
Target? helperTarget(String? href) {
  if (href == null) return null;
  final Uri uri;
  final Map<String, String> query;
  try {
    uri = Uri.parse(href);
    if (uri.scheme != helperScheme) return null;
    query = uri.queryParameters;
  } on Object {
    // An address that is not one, or `%` followed by no code.
    return null;
  }
  final kind = uri.path.toUpperCase().replaceAll('-', '_');
  final fields = <String, Object?>{
    for (final MapEntry(:key, :value) in query.entries)
      if (value.isNotEmpty) key: _typed(value),
  };
  final JsonMap json;
  if (kind == TargetKind.report.wire) {
    json = {
      'kind': kind,
      for (final e in fields.entries)
        if (_reportFields.contains(e.key)) e.key: e.value,
      if (fields.keys.any((k) => !_reportFields.contains(k)))
        'params': {
          for (final e in fields.entries)
            if (!_reportFields.contains(e.key)) e.key: e.value,
        },
      // A link to a report with its parameters shows its figures at once.
      if (!fields.containsKey('run')) 'run': true,
    };
  } else {
    json = {
      'kind': kind,
      for (final e in fields.entries)
        e.key: e.key == 'year'
            ? int.tryParse('${e.value}') ?? e.value
            : e.value,
    };
  }
  try {
    return Target.parse(json);
  } on TargetError {
    return null;
  }
}

/// A flag is a flag; everything else stays a text (an account «361», a code).
Object _typed(String value) => switch (value) {
  'true' => true,
  'false' => false,
  _ => value,
};

final _image = RegExp(r'!\[([^\]]*)\]\([^)]*\)');
final _link = RegExp(r'\[([^\]]*)\]\(\s*<?([^)\s>]*)>?[^)]*\)');

/// The Markdown of an answer with only the links to screens left: an image and
/// a link elsewhere become their text.
String helperMarkdown(String text) => text
    .replaceAllMapped(_image, (m) => m[1]!)
    .replaceAllMapped(
      _link,
      (m) => helperTarget(m[2]) == null ? m[1]! : '[${m[1]}](${m[2]})',
    );

/// The most next steps shown under an answer, and the longest of them.
const _mostSteps = 3;
const _longestStep = 80;

final _step = RegExp(
  r'^[ \t]*(?:(?:[-*•]|\d+[.)])[ \t]+)?\[([^\]\n]+)\]\(\s*<?virno:ask[^)]*\)[ \t.,;]*$',
  multiLine: true,
);
final _stepInside = RegExp(r'\[([^\]\n]+)\]\(\s*<?virno:ask[^)]*\)');

/// The answer [text] apart from the next steps the model offers in it, each on
/// a line of its own as `[a question](virno:ask)`. The person sees a step as a
/// button with these words, and a press asks exactly them: nothing hidden goes
/// into the conversation.
({String text, List<String> next}) helperNextSteps(String text) {
  final next = <String>{};
  void take(String step) {
    final words = step.replaceAll(RegExp(r'[*_`]'), '').trim();
    if (words.isEmpty || words.length > _longestStep) return;
    if (next.length < _mostSteps) next.add(words);
  }

  final rest = text
      .replaceAllMapped(_step, (m) {
        take(m[1]!);
        return '';
      })
      // One in the middle of a sentence stays there as its words.
      .replaceAllMapped(_stepInside, (m) => m[1]!)
      .trimRight();
  // An answer of nothing but steps is shown as it came.
  return rest.trim().isEmpty
      ? (text: text, next: const [])
      : (text: rest, next: List.unmodifiable(next));
}
