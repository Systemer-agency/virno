/// A set of changes a client module asks to put into the form open on screen
/// (the client half of «Зміни у відкритій формі»). The values go into the
/// fields as if the user typed them (the same checks, the same links of the
/// server, the same recalculation), or nothing changes at all. Nothing is saved
/// or posted: the form becomes «changed, not saved», as after typing.
///
/// This is pure data and the stamp of a form. A form that can take the changes
/// registers [ScreenEditsApply] with its page context
/// (`core/diagnostics/client_diagnostics.dart`, `PageContext.applyEdits`), and
/// a module calls `ScreenContextReader.applyEdits`
/// (`shell/screen_context.dart`). The core does not know who calls.
library;

import 'dart:convert';

import 'json.dart';
import 'wire_enum.dart';

export 'wire_enum.dart' show WireEnum;

/// Applies [ScreenEdits] to the form that registered it.
typedef ScreenEditsApply = Future<ScreenEditResult> Function(ScreenEdits edits);

/// The stamp of a form in its current state ([ScreenEdits.stamp]), opaque to
/// every reader but the client.
///
/// A saved form without unsaved changes is `v<version>`; a new form or one with
/// unsaved changes is `v<version>-<hash of the values>`, because the version
/// with only a «changed» flag would not show that the user typed more into an
/// already changed form. Only values go into the hash (the details, the header,
/// the rows, the state, the version, the deletion mark), never what the server
/// shows about them (`<field>$`, the totals, the field states, the notices), so
/// a recalculation answer that only named a reference or summed the rows leaves
/// the stamp as it was. The same values give the same stamp regardless of the
/// key order.
String screenStamp(JsonMap? body, {required bool unsaved}) {
  final version = switch (body?['version']) {
    final int v => v,
    _ => 0,
  };
  if (!unsaved && version > 0) return 'v$version';
  final canonical = jsonEncode(_canonical(body ?? const {}, top: true));
  return 'v$version-${_hash(canonical, 0x811c9dc5)}'
      '${_hash(canonical, 0x050c5d1f)}';
}

/// What the server answers besides the values of a form: not in the stamp.
const _notValues = {
  'unsavedChanges',
  'totals',
  'typeLabel',
  'currency',
  'fieldStates',
  'matrixInfo',
  'availableActions',
  'refAccess',
  'warnings',
  'choiceNotices',
  'businessState',
  'parties',
};

/// [value] with the keys of every map sorted and without what the server shows
/// about the values (`<key>$`, and [_notValues] at the top level).
Object? _canonical(Object? value, {bool top = false}) => switch (value) {
  final Map<Object?, Object?> m => {
    for (final k in (m.keys.map((k) => '$k').toList()..sort()))
      if (!k.contains(r'$') && !(top && _notValues.contains(k)))
        k: _canonical(m[k]),
  },
  final List<Object?> l => [for (final v in l) _canonical(v)],
  _ => value,
};

/// 32-bit FNV-1a over the code units of [text], starting from [seed], as 8 hex
/// digits. It gives the same result on the VM and in a browser: the product
/// stays below 2^53, because `h × 2^24` is taken as its low byte shifted.
String _hash(String text, int seed) {
  var h = seed;
  for (final c in text.codeUnits) {
    h = (h ^ c) & 0xffffffff;
    h = (((h & 0xff) << 24) + h * 403) & 0xffffffff;
  }
  return h.toRadixString(16).padLeft(8, '0');
}

/// Which form the changes are for: from the screen context at the moment
/// it was read.
final class ScreenEditTarget {
  const ScreenEditTarget({required this.kind, required this.type, this.id});

  factory ScreenEditTarget.fromJson(JsonMap json) => ScreenEditTarget(
    kind: '${json['kind'] ?? ''}',
    type: '${json['type'] ?? ''}',
    id: switch (json['id']) {
      final String s when s.isNotEmpty => s,
      _ => null,
    },
  );

  /// `document` or `catalogItem` (`ScreenObject.kind`).
  final String kind;

  /// The document type, the code of the catalog (`ScreenObject.type`).
  final String type;

  /// `ScreenObject.id`: a new document has the id of its draft. A new catalog
  /// element has none, and then the kind, the type and the stamp identify the
  /// form.
  final String? id;

  JsonMap toJson() => {'kind': kind, 'type': type, 'id': ?id};
}

/// What one change does. In the API it is the Dart name in UPPER_SNAKE_CASE
/// (`SET`, `ADD_ROW`, [WireEnum.wire]).
enum ScreenEditOp {
  /// Puts a value into a header field, a document detail or a cell.
  set,

  /// Add a row at the end of a table part.
  addRow,

  /// Remove a row: not in the first version, always refused
  /// ([ScreenEditCode.rowDeleteUnsupported]).
  removeRow;

  static ScreenEditOp? of(Object? wire) =>
      wire == null ? set : parseWire(values, wire);
}

/// One change ([ScreenEdits.edits]).
final class ScreenEdit {
  const ScreenEdit._(this.op, this.path, this.value);

  /// Puts [value] at [path]: a header field (`counterparty`, also
  /// `header.counterparty`), a detail (`date`, `number`, `comment`) or a cell
  /// (`goods[1].qty`, the index counted from 0). The value is as the form body
  /// keeps it: an item id as text, a number as text or number, a date
  /// `YYYY-MM-DD`, `null` for empty. Never an item name: the client asks the
  /// server for it.
  const ScreenEdit.set(String path, Object? value)
    : this._(ScreenEditOp.set, path, value);

  /// Adds a row at the end of the table part [table] with [values] keyed by
  /// field name. Later changes address the new row by its index (the number of
  /// rows before it).
  ScreenEdit.addRow(String table, JsonMap values)
    : this._(ScreenEditOp.addRow, table, values);

  /// Removes the row [row] of [table]: refused in the first version.
  ScreenEdit.removeRow(String table, int row)
    : this._(ScreenEditOp.removeRow, '$table[$row]', null);

  /// `null` if this client does not know the change (the [path] says which).
  static ScreenEdit? fromJson(Object? json) {
    if (json is! Map) return null;
    final m = asJsonMap(json);
    final op = ScreenEditOp.of(m['op']);
    final path = m['path'];
    if (op == null || path is! String) return null;
    return ScreenEdit._(op, path, m['value']);
  }

  final ScreenEditOp op;
  final String path;
  final Object? value;

  JsonMap toJson() => {
    if (op != ScreenEditOp.set) 'op': op.wire,
    'path': path,
    'value': value,
  };
}

/// A set of changes for the form [target] read with the stamp [stamp].
final class ScreenEdits {
  const ScreenEdits({
    required this.target,
    required this.stamp,
    required this.edits,
    this.by,
    this.unknown = const [],
  });

  /// Reads the JSON of a module's service (with the keys of [toJson]). A change
  /// this client cannot read goes to [unknown]: the set is then rejected with
  /// [ScreenEditCode.unknownPath], not silently cut.
  factory ScreenEdits.fromJson(JsonMap json) {
    final edits = <ScreenEdit>[];
    final unknown = <String>[];
    final list = json['edits'];
    for (final (i, e) in (list is List ? list : const <Object?>[]).indexed) {
      if (ScreenEdit.fromJson(e) case final edit?) {
        edits.add(edit);
      } else {
        final path = e is Map ? e['path'] : null;
        unknown.add(path is String ? path : 'edits[$i]');
      }
    }
    final target = json['target'];
    return ScreenEdits(
      target: ScreenEditTarget.fromJson(
        target is Map ? asJsonMap(target) : const {},
      ),
      stamp: '${json['stamp'] ?? ''}',
      edits: edits,
      by: switch (json['by']) {
        final String s when s.trim().isNotEmpty => s.trim(),
        _ => null,
      },
      unknown: unknown,
    );
  }

  final ScreenEditTarget target;

  /// `ScreenObject.stamp` of the moment the form was read.
  final String stamp;

  /// In order: an added row is reached by the changes after it.
  final List<ScreenEdit> edits;

  /// Who fills the form, as the module names it for the strip over the form
  /// («Помічник» gives «Помічник заповнив 2 поля»); with `null` it reads
  /// «Заповнено 2 поля». The client does not know who it is.
  final String? by;

  /// The paths of the changes [ScreenEdits.fromJson] could not read.
  final List<String> unknown;

  JsonMap toJson() => {
    'target': target.toJson(),
    'stamp': stamp,
    'by': ?by,
    'edits': [for (final e in edits) e.toJson()],
  };
}

/// A parsed path of a change: a header field or a document detail ([field]
/// only), a table part ([table] only), a row ([table] and [row]) or a cell (all
/// three).
typedef ScreenEditPath = ({String? table, int? row, String? field});

final _pathPattern = RegExp(
  r'^(?:header\.)?([A-Za-z_][A-Za-z0-9_]*)(?:\[(\d+)\](?:\.([A-Za-z_][A-Za-z0-9_]*))?)?$',
);

/// The [ScreenEditPath] of [path]; `null` if it is not a form path.
ScreenEditPath? parseScreenEditPath(String path) {
  final m = _pathPattern.firstMatch(path);
  if (m == null) return null;
  final row = m.group(2);
  if (row == null) return (table: null, row: null, field: m.group(1));
  return (table: m.group(1), row: int.parse(row), field: m.group(3));
}

/// What became of a set of changes or of one change. In the API it is the Dart
/// name in UPPER_SNAKE_CASE (`APPLIED`, `OTHER_FORM`, [WireEnum.wire]).
enum ScreenEditCode {
  /// Every change is in the form.
  applied,

  /// The target's form is not on screen: another document or kind is open, a
  /// card is over the form, the form is closed, or the page has no form.
  otherForm,

  /// The form changed after it was read (another stamp), or it is being
  /// saved right now.
  changed,

  /// The document is posted, marked for deletion or open for viewing only
  /// (no right to change it, a closed period, a service document).
  notEditable,

  /// The field is calculated, read-only or hidden by the server's state.
  readOnlyField,

  /// No such field, table part or row.
  unknownPath,

  /// A value of the wrong shape, or one the server did not take in the
  /// recalculation.
  invalidValue,

  /// Removing rows: not in the first version.
  rowDeleteUnsupported,

  /// The reference does not pass the choice filter of its field (a contract
  /// of another counterparty, a subconto of another kind).
  referenceFiltered,

  /// The server did not answer the recalculation, so nothing changed.
  failed,
}

/// One change that was not applied: where and why, in words for the user.
final class ScreenEditRefusal {
  const ScreenEditRefusal({
    required this.path,
    required this.code,
    required this.message,
  });

  final String path;
  final ScreenEditCode code;
  final String message;

  JsonMap toJson() => {'path': path, 'code': code.wire, 'message': message};

  @override
  String toString() => '${code.wire} $path: $message';
}

/// The result of [ScreenEditsApply]: either everything was applied or nothing.
final class ScreenEditResult {
  const ScreenEditResult._({
    required this.code,
    required this.message,
    this.applied = const [],
    this.refusals = const [],
  });

  /// Every change is in the form; [applied] holds their paths.
  const ScreenEditResult.applied(
    List<String> applied, {
    required String message,
  }) : this._(code: ScreenEditCode.applied, message: message, applied: applied);

  /// Nothing changed: the result carries the code of the first refusal and
  /// lists all of them.
  factory ScreenEditResult.refused(List<ScreenEditRefusal> refusals) {
    assert(refusals.isNotEmpty);
    return ScreenEditResult._(
      code: refusals.first.code,
      message: refusals.length == 1
          ? refusals.first.message
          : '${refusals.first.message} (і ще відмов: ${refusals.length - 1})',
      refusals: List.unmodifiable(refusals),
    );
  }

  /// Nothing changed, for a reason that applies to the whole set
  /// ([ScreenEditCode.otherForm], [ScreenEditCode.changed],
  /// [ScreenEditCode.notEditable], [ScreenEditCode.failed]).
  factory ScreenEditResult.whole(ScreenEditCode code, String message) =>
      ScreenEditResult.refused([
        ScreenEditRefusal(path: '', code: code, message: message),
      ]);

  /// [ScreenEditCode.applied] or the code of the first refusal.
  final ScreenEditCode code;

  /// For the user: what was done, or why nothing was.
  final String message;

  final List<String> applied;
  final List<ScreenEditRefusal> refusals;

  bool get isApplied => code == ScreenEditCode.applied;

  JsonMap toJson() => {
    'status': code.wire,
    'message': message,
    if (applied.isNotEmpty) 'applied': applied,
    if (refusals.isNotEmpty) 'refusals': [for (final r in refusals) r.toJson()],
  };

  @override
  String toString() => '${code.wire}: $message';
}

/// Puts keyboard focus into the field at a path of the form that registered it
/// (`PageContext.focusField`; `ScreenContextReader.focusField`). The path uses
/// the notation the form gives in its errors and in the copy of a refusal
/// (`RefusalField.path`): `counterparty`, `header.counterparty`,
/// `goods[0].qty`, `data.edrpou` in a card. It gets there the way «Наступна
/// помилка» (F8) leads to a place: the tab of the table part, the row, the
/// scroll, the card of the row on a phone. The call is synchronous: the code is
/// known at once, and for a cell on another tab the focus comes with the next
/// frame.
typedef ScreenFieldFocus = ScreenFocusCode Function(String path);

/// What became of a request to put keyboard focus into a field
/// (`ScreenContextReader.focusField`). In the API it is the Dart name in
/// UPPER_SNAKE_CASE (`FOCUSED`, `UNKNOWN_PATH`, [WireEnum.wire]).
enum ScreenFocusCode {
  /// The field has keyboard focus (or gets it with the next frame: a cell of a
  /// table part on another tab).
  focused(''),

  /// The target's form is open but not on top (a card opened from its field, a
  /// dialog over it), or the form on top accepts no such request.
  otherForm('Зараз відкрито іншу форму'),

  /// The form has no such field, table part, row or column: hidden by the
  /// server's state, a row removed since, a path of another form.
  unknownPath('Такого поля на формі немає'),

  /// The target's form is no longer open.
  closed('Форму вже закрито');

  const ScreenFocusCode(this.message);

  /// For the user, when the focus did not go there; empty for [focused].
  final String message;
}
