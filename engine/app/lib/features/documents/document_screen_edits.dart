import '../../core/api/ledger_api.dart';
import '../../core/format/plural.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/prepared_values.dart';
import '../../core/rpc/rpc_exception.dart';
import '../../core/screen_edits.dart';
import '../../core/validation/validation_errors.dart';
import 'document_editor.dart';
import 'prepared_document.dart' show namePreparedRefs;

/// The document details a change may set by name (top-level keys of the body,
/// not header fields).
const _requisites = {
  'date': FieldRole.date,
  'number': FieldRole.number,
  'comment': FieldRole.comment,
};

/// Applies a module's [edits] to the document of [e] as if the user had typed
/// them («Зміни у відкритій формі»):
///
/// 1. The document as a whole must be not posted, not marked for deletion and
///    not read-only: the form's [readOnly] (a service document, a closed
///    period, a lost right) and the server's «Записати» (`availableActions`).
/// 2. Every change is checked against the description of its field in the
///    metadata: the field, the table part and the row exist, the field may be
///    changed (not calculated, not read only, not hidden by the server's
///    state), and the value has the shape of its kind ([PreparedValues], the
///    only rule for values that come from outside the form). A row is added
///    with the defaults of its fields, as Ins adds one.
/// 3. The changed document goes to `doc.recalculate` with the changed paths in
///    `changed`, the same call a typed value makes: the server clears and fills
///    the dependent fields (a new counterparty removes the old one's contract)
///    and sums the rows and the totals.
/// 4. A reference is rejected, with the server's words, if the response does
///    not keep it (a link cleared it) or its field does not offer it, as
///    decided by the same choice query the picker and the typed search send
///    ([_offered]: a contract of another counterparty, an item of another
///    organization, a group). For a reference to a document, it is rejected on
///    a new server warning about it. The names of the references come from the
///    server ([namePreparedRefs]).
/// 5. The form must still be what it was when the changes started ([stampNow],
///    [DocumentEditor.editSeq]), and no value they set may be in the middle of
///    typing ([typing]: a field or a cell the user typed into and has not left,
///    including one stepped aside while the keyboard is in a panel, would put
///    its text back over the value when left).
///
/// Any rejection rejects the whole set, and the form stays exactly as it was;
/// all rejections are listed. Otherwise the response goes into the form as one
/// edit ([DocumentEditor.applyAssisted]): the form is changed and not saved,
/// the changed fields are marked, and «Повернути, як було» is offered. Nothing
/// is saved or posted.
Future<ScreenEditResult> applyDocumentEdits(
  DocumentEditor e,
  ScreenEdits edits, {
  required bool readOnly,
  required String? Function() stampNow,
  Set<String> Function() typing = _nothingTyped,
  Map<String, AccountMeta> accounts = const {},
  Map<String, SubcontoKind> kinds = const {},
}) async {
  final doc = e.doc;
  if (doc == null) {
    return ScreenEditResult.whole(
      ScreenEditCode.otherForm,
      'Документ ще відкривається — запитайте ще раз',
    );
  }
  if (e.busy) {
    return ScreenEditResult.whole(
      ScreenEditCode.changed,
      'Документ саме записується — запитайте ще раз',
    );
  }
  if (_whyNotEditable(e, doc, readOnly: readOnly) case final why?) {
    return ScreenEditResult.whole(ScreenEditCode.notEditable, why);
  }
  final meta = e.meta;
  final refusals = <ScreenEditRefusal>[
    for (final p in edits.unknown)
      ScreenEditRefusal(
        path: p,
        code: ScreenEditCode.unknownPath,
        message: 'Зміну «$p» не розпізнано',
      ),
  ];
  void refuse(String path, ScreenEditCode code, String message) =>
      refusals.add(ScreenEditRefusal(path: path, code: code, message: message));

  var next = doc;
  final paths = <String>[];
  final refs = <RefSlot>[];

  /// Takes the value of [f] from [v] by the only rule for values from outside;
  /// `null` if it is rejected (the rejection is already recorded).
  (Object?,)? take(FieldMeta f, Object? v, List<Object> at, String path) {
    final walk = PreparedValues();
    final taken = walk.takeFields(
      {f.name: v},
      fields: [f],
      owner: '',
      what: 'Значення',
    );
    if (walk.notAccepted.isNotEmpty) {
      refuse(path, ScreenEditCode.invalidValue, walk.notAccepted.first);
      return null;
    }
    // The references found, at their place in the document.
    for (final r in walk.refs) {
      refs.add((
        path: [...at, ...r.path.skip(1)],
        field: r.field,
        id: r.id,
        place: _placeOf(meta, at, f),
      ));
    }
    return (taken[f.name],);
  }

  for (final edit in edits.edits) {
    final path = edit.path;
    switch (edit.op) {
      case ScreenEditOp.removeRow:
        refuse(
          path,
          ScreenEditCode.rowDeleteUnsupported,
          'Рядки так не видаляються — видаліть рядок вручну',
        );
      case ScreenEditOp.addRow:
        final p = parseScreenEditPath(path);
        final table = p == null || p.table != null
            ? null
            : meta.table(p.field!);
        if (table == null) {
          refuse(
            path,
            ScreenEditCode.unknownPath,
            'Табличної частини «$path» у документа виду «${meta.label}» '
            'немає',
          );
          continue;
        }
        if (next.fieldStates.isTableReadOnly(table.name)) {
          refuse(
            path,
            ScreenEditCode.readOnlyField,
            'Табличну частину «${table.label}» змінювати не можна',
          );
          continue;
        }
        final given = edit.value;
        if (given is! Map) {
          refuse(
            path,
            ScreenEditCode.invalidValue,
            'Новий рядок табличної частини «${table.label}» має бути '
            'об\'єктом полів',
          );
          continue;
        }
        final index = next.rows(table.name).length;
        final row = <String, Object?>{
          for (final f in table.fields)
            if (f.defaultValue != null) f.name: f.defaultValue,
        };
        for (final MapEntry(:key, :value) in asJsonMap(given).entries) {
          if (key.contains(r'$')) continue;
          final cell = '${table.name}[$index].$key';
          final f = table.fields.where((f) => f.name == key).firstOrNull;
          if (f == null) {
            refuse(
              cell,
              ScreenEditCode.unknownPath,
              'Поля «$key» у табличній частині «${table.label}» немає',
            );
            continue;
          }
          if (f.computed || f.readOnly) {
            refuse(
              cell,
              ScreenEditCode.readOnlyField,
              'Поле «${f.label}» табличної частини «${table.label}» '
              'заповнює програма',
            );
            continue;
          }
          if (take(f, value, [table.name, index, key], cell) case final v?) {
            row[key] = v.$1;
            paths.add(cell);
          }
        }
        next = next.withRowInserted(table.name, index, row);
      case ScreenEditOp.set:
        final p = parseScreenEditPath(path);
        if (p == null || p.field == null) {
          refuse(path, ScreenEditCode.unknownPath, 'Поля «$path» немає');
          continue;
        }
        final name = p.field!;
        final tableName = p.table;
        if (tableName == null) {
          if (_requisites[name] case final role?) {
            final model = meta.fieldByRole(role);
            final state = next.fieldStates.stateOf(name);
            if (state.isReadOnly ||
                (model?.readOnly ?? false) ||
                (model?.computed ?? false)) {
              refuse(
                name,
                ScreenEditCode.readOnlyField,
                'Реквізит «${model?.label ?? name}» змінювати не можна',
              );
              continue;
            }
            final v = edit.value;
            final text = v == null ? null : (v is String ? v : null);
            final validDate =
                text != null && RegExp(r'^\d{4}-\d{2}-\d{2}$').hasMatch(text);
            if ((v != null && text == null) ||
                (role == FieldRole.date && !validDate)) {
              refuse(
                name,
                ScreenEditCode.invalidValue,
                role == FieldRole.date
                    ? 'Дата документа — у вигляді РРРР-ММ-ДД'
                    : 'Значення реквізиту «${model?.label ?? name}» має бути '
                          'текстом',
              );
              continue;
            }
            next = switch (role) {
              FieldRole.date => next.copyWith(date: text),
              FieldRole.number => next.copyWith(number: text?.trim() ?? ''),
              // Only the date, the number and the comment can come from
              // [_requisites].
              FieldRole.comment ||
              FieldRole.org ||
              FieldRole.counterparty ||
              FieldRole.contract ||
              FieldRole.warehouse ||
              FieldRole.amount ||
              FieldRole.currency ||
              FieldRole.operation => next.copyWith(comment: text ?? ''),
            };
            paths.add(name);
            continue;
          }
          final field = meta.fields.where((f) => f.name == name).firstOrNull;
          if (field == null) {
            refuse(
              name,
              ScreenEditCode.unknownPath,
              'Поля «$name» у шапці документа виду «${meta.label}» немає',
            );
            continue;
          }
          final f = field.resolveFor(next.header, accounts, kinds);
          final state = next.fieldStates.stateOf(name);
          if (f.computed || f.readOnly || state.isReadOnly || state.isHidden) {
            refuse(
              name,
              ScreenEditCode.readOnlyField,
              state.isHidden
                  ? 'Поле «${f.label}» зараз не показується'
                  : 'Поле «${f.label}» змінювати не можна',
            );
            continue;
          }
          if (take(f, edit.value, [name], name) case final v?) {
            next = next.withHeaderValue(name, v.$1);
            paths.add(name);
          }
          continue;
        }
        final table = meta.table(tableName);
        final row = p.row!;
        final rows = next.rows(tableName);
        if (table == null) {
          refuse(
            path,
            ScreenEditCode.unknownPath,
            'Табличної частини «$tableName» у документа виду '
            '«${meta.label}» немає',
          );
          continue;
        }
        if (row < 0 || row >= rows.length) {
          refuse(
            path,
            ScreenEditCode.unknownPath,
            'Рядка ${row + 1} у табличній частині «${table.label}» немає',
          );
          continue;
        }
        final field = table.fields.where((f) => f.name == name).firstOrNull;
        if (field == null) {
          refuse(
            path,
            ScreenEditCode.unknownPath,
            'Поля «$name» у табличній частині «${table.label}» немає',
          );
          continue;
        }
        final f = field.resolveFor(rows[row], accounts, kinds);
        final state = next.fieldStates.stateOfCell(tableName, row, name);
        if (f.computed ||
            f.readOnly ||
            next.fieldStates.isCellReadOnly(tableName, row, name) ||
            state.isHidden) {
          refuse(
            path,
            ScreenEditCode.readOnlyField,
            'Поле «${f.label}» у рядку ${row + 1} табличної частини '
            '«${table.label}» змінювати не можна',
          );
          continue;
        }
        if (take(f, edit.value, [tableName, row, name], path) case final v?) {
          next = next.withCell(tableName, row, name, v.$1);
          paths.add('$tableName[$row].$name');
        }
    }
  }
  if (refusals.isNotEmpty) return ScreenEditResult.refused(refusals);
  if (_typed(e, paths, typing()) case final typed?) return typed;
  if (paths.isEmpty) {
    return const ScreenEditResult.applied([], message: 'Змін немає');
  }

  // Recalculates on the server as for typed values, sending these paths and the
  // ones the user changed that the server has not answered yet.
  final seq = e.editSeq;
  final stamp = stampNow();
  final Document answer;
  try {
    answer = await e.api.docRecalc(
      next,
      changed: {...e.changedPaths, ...paths}.toList(),
    );
  } on RpcException catch (error) {
    if (error.code < 0) return _failed();
    if (error.isForbidden) {
      return ScreenEditResult.whole(ScreenEditCode.notEditable, error.message);
    }
    final fields = ValidationErrors.of(
      error,
      form: ValidationForm.document,
    ).all;
    return ScreenEditResult.refused([
      if (fields.isEmpty)
        ScreenEditRefusal(
          path: '',
          code: ScreenEditCode.invalidValue,
          message: error.message,
        ),
      for (final f in fields)
        ScreenEditRefusal(
          path: f.fieldPath ?? '',
          code: ScreenEditCode.invalidValue,
          message: f.message,
        ),
    ]);
  } on Object {
    return _failed();
  }

  // Each reference must stay as it was set and be one its field offers; one
  // cleared by a server link fails. A reference to an item is checked on the
  // form as the server returned it, with the same query the picker and the
  // typed search of the field send (`catalog.list {choice}`: the conditions of
  // the dependent fields, the organization, no groups, no items marked for
  // deletion). A reference to a document, which that query cannot find by its
  // id, is checked by whether the server has a new warning about it.
  final values = <String, Object?>{...answer.header, ...answer.tables};
  final List<bool?> offered;
  try {
    offered = await Future.wait([
      for (final r in refs)
        _offered(
          e.api,
          answer,
          r,
          values: values,
          accounts: accounts,
          kinds: kinds,
        ),
    ]);
  } on Object {
    return _failed();
  }
  for (final (i, r) in refs.indexed) {
    final path = refPath(r.path);
    final slot = valueSlot(values, r.path);
    final kept = slot != null && slot.$1[slot.$2] == r.id;
    final notice = answer.choiceNotices
        .where((n) => n.field == path)
        .firstOrNull;
    final warning = answer.warnings.where((w) => w.field == path).firstOrNull;
    final before = {
      for (final w in doc.warnings)
        if (w.field == path) w.message,
    };
    final warnedAnew = answer.warnings.any(
      (w) => w.field == path && !before.contains(w.message),
    );
    final passes = switch (offered[i]) {
      final bool listed => listed,
      null => !warnedAnew,
    };
    if (!kept || !passes) {
      refuse(
        path,
        ScreenEditCode.referenceFiltered,
        notice?.line ??
            warning?.line ??
            'Значення ${r.place} не підходить за умовами вибору',
      );
    }
  }
  if (refusals.isNotEmpty) return ScreenEditResult.refused(refusals);

  // Takes the names beside the references from the server.
  final (Document, List<String>)? named;
  try {
    named = await namePreparedRefs(
      e.api,
      answer,
      refs,
      accounts: accounts,
      kinds: kinds,
    );
  } on Object {
    return _failed();
  }
  if (named != null && named.$2.isNotEmpty) {
    return ScreenEditResult.refused([
      for (final line in named.$2)
        ScreenEditRefusal(
          path: '',
          code: ScreenEditCode.invalidValue,
          message: line,
        ),
    ]);
  }

  // The form must not have changed meanwhile: if the user typed, a save began
  // or a new version arrived, nothing is written over it.
  if (e.editSeq != seq || e.busy || e.doc == null || stampNow() != stamp) {
    return ScreenEditResult.whole(
      ScreenEditCode.changed,
      'Документ змінився — запитайте ще раз',
    );
  }
  if (_typed(e, paths, typing()) case final typed?) return typed;
  final count = paths.length;
  e.applyAssisted(
    named?.$1 ?? answer,
    marked: {...paths, for (final n in answer.choiceNotices) n.field},
    count: count,
    by: edits.by,
    notices: answer.choiceNotices,
  );
  return ScreenEditResult.applied(
    paths,
    message: assistedText(edits.by, count),
  );
}

Set<String> _nothingTyped() => const {};

/// Returns [ScreenEditCode.changed] if a value at one of [paths] is being typed
/// ([typing]), `null` otherwise.
ScreenEditResult? _typed(
  DocumentEditor e,
  List<String> paths,
  Set<String> typing,
) {
  final path = paths.where(typing.contains).firstOrNull;
  if (path == null) return null;
  final meta = e.meta;
  final p = parseScreenEditPath(path);
  final name = p?.field ?? path;
  final table = p?.table == null ? null : meta.table(p!.table!);
  final f = table != null
      ? table.fields.where((f) => f.name == name).firstOrNull
      : switch (_requisites[name]) {
          final role? => meta.fieldByRole(role),
          null => meta.fields.where((f) => f.name == name).firstOrNull,
        };
  final label = f?.label ?? (name == 'comment' ? 'Коментар' : name);
  final where = table == null
      ? '«$label»'
      : '«$label» у рядку ${p!.row! + 1} табличної частини «${table.label}»';
  return ScreenEditResult.whole(
    ScreenEditCode.changed,
    'У полі $where ще набирають — завершіть набір і запитайте ще раз',
  );
}

/// «Помічник заповнив 2 поля», «Заповнено 2 поля» ([ScreenEdits.by]).
String assistedText(String? by, int count) {
  final fields = counted(count, 'поле', 'поля', 'полів');
  return by == null ? 'Заповнено $fields' : '$by заповнив $fields';
}

/// The path of a reference in the notation of the server: `counterparty`,
/// `goods[0].item`, `address.country`.
String refPath(List<Object> path) {
  final out = StringBuffer();
  for (final step in path) {
    if (step is int) {
      out.write('[$step]');
    } else {
      if (out.isNotEmpty) out.write('.');
      out.write(step);
    }
  }
  return out.toString();
}

/// Whether the field of [r] offers its item in [doc] (the response of the
/// recalculation, with its header and table parts in [values]). It sends the
/// query of the field's picker and typed search (`catalog.list` with the
/// field's choice, opened on the item: `around`) and checks that the item is
/// listed. `null` means it was not asked: the value is no longer there (a link
/// cleared it), it is a reference to a document (`doc.list` finds no document
/// by its id) or a part of a composite value, the client cannot tell its type,
/// or the server does not describe the field for a choice (`1001`). Throws if
/// the server fails to answer.
Future<bool?> _offered(
  LedgerApi api,
  Document doc,
  RefSlot r, {
  required JsonMap values,
  required Map<String, AccountMeta> accounts,
  required Map<String, SubcontoKind> kinds,
}) async {
  final path = r.path;
  final slot = valueSlot(values, path);
  if (slot == null || slot.$1[slot.$2] != r.id) return null;
  final (container, _) = slot;
  final String? table;
  final JsonMap? row;
  switch (path) {
    case [final String _]:
      (table, row) = (null, null);
    case [final String t, final int _, final String _]:
      (table, row) = (t, container);
    default:
      return null;
  }
  final field = r.field.resolveFor(container, accounts, kinds);
  final type = field.refType;
  if (type == null || field.isDocumentRef) return null;
  try {
    final page = await api.catalogList(
      type: type,
      around: r.id,
      limit: 1,
      choice: (
        form: ChoiceForm.document(doc.type),
        field: field.name,
        table: table,
        org: doc.org,
        date: doc.date,
        values: doc.header,
        row: row,
      ),
    );
    return page.items.any((i) => i.id == r.id);
  } on RpcException catch (error) {
    if (error.code < 0) rethrow;
    return null;
  }
}

/// Why the document accepts no changes from a module; `null` if it does.
String? _whyNotEditable(
  DocumentEditor e,
  Document doc, {
  required bool readOnly,
}) {
  if (doc.isPosted) {
    return 'Документ проведено: його поля так не заповнюються — спершу '
        'скасуйте проведення або змініть поля вручну';
  }
  if (doc.deletionMark) return 'Документ позначено на вилучення';
  if (readOnly || !doc.availableActions.isEnabled('edit')) {
    final reason =
        doc.fieldStates.stateOf('').hint ??
        doc.availableActions.reasonOf('edit');
    return reason == null
        ? 'Документ відкрито лише для перегляду'
        : 'Документ відкрито лише для перегляду: $reason';
  }
  return null;
}

/// Where the field [f] at [at] is, in words for the user: «поля «Договір»»,
/// «поля «Номенклатура» у рядку 2 табличної частини «Товари»».
String _placeOf(DocumentTypeMeta meta, List<Object> at, FieldMeta f) {
  if (at.length >= 2 && at[0] is String && at[1] is int) {
    final table = meta.table(at[0] as String);
    return 'поля «${f.label}» у рядку ${(at[1] as int) + 1} табличної '
        'частини «${table?.label ?? at[0]}»';
  }
  return 'поля «${f.label}»';
}

ScreenEditResult _failed() => ScreenEditResult.whole(
  ScreenEditCode.failed,
  'Сервер не відповів — нічого не змінено, спробуйте ще раз',
);
