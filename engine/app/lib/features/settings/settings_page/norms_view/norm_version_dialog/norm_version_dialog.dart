import 'dart:async';
import 'dart:convert';

import 'package:material_ui/material_ui.dart';

import '../../../../../core/format/decimal.dart';
import '../../../../../core/format/formatters.dart';
import '../../../../../core/json.dart';
import '../../../../../core/models/models.dart';
import '../../../../../core/rpc/rpc_exception.dart';
import '../../../../../core/ui/actions/app_commands.dart';
import '../../../../../core/ui/ds/ds.dart';
import '../../../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../../../core/ui/form_dialog/form_dialog.dart';
import '../../../settings_api.dart';
import '../norm_closed_months_dialog/norm_closed_months_dialog.dart';

/// Writes a version: `norms.versions.set` of [v] with `trial` /
/// `confirmClosedMonths`.
typedef NormVersionWrite = Future<NormWriteResult> Function(
  NormVersion v, {
  required bool trial,
  required bool confirm,
});

/// The editor of [norm]'s value by its form: a number with its unit as the
/// hint, yes / no, or a variant from the list; `null` for a list, whose rows
/// are edited under the fields.
FieldMeta? normValueField(NormInfo norm) {
  const yesNo = [
    EnumValue(value: '1', label: 'так'),
    EnumValue(value: '0', label: 'ні'),
  ];
  if (norm.form == NormForm.switch_ || norm.unit == NormUnit.flag) {
    return const FieldMeta(
      name: 'value',
      label: 'Значення',
      kind: FieldKind.enum_,
      required: true,
      enumValues: yesNo,
    );
  }
  return switch (norm.form) {
    NormForm.list => null,
    NormForm.choice => FieldMeta(
      name: 'value',
      label: 'Значення',
      kind: FieldKind.enum_,
      required: true,
      enumValues: [
        for (final c in norm.choices) EnumValue(value: c.code, label: c.label),
      ],
    ),
    NormForm.switch_ || NormForm.value || NormForm.series => FieldMeta(
      name: 'value',
      label: 'Значення',
      kind: switch (norm.kind) {
        NormKind.integer => FieldKind.int_,
        NormKind.code when norm.unit == NormUnit.month => FieldKind.period,
        NormKind.code => FieldKind.string,
        NormKind.decimal ||
        NormKind.amount ||
        NormKind.monthlySeries ||
        NormKind.list ||
        null => FieldKind.decimal,
      },
      required: true,
      hint: norm.unitLabel,
    ),
  };
}

/// The fields of a new version of [norm]: «Діє з», «Діє по», the value, the
/// kind of the basis, the act, the date of the act, the article, the
/// redaction and the note.
List<FieldMeta> normVersionFields(NormInfo norm) => [
  const FieldMeta(
    name: 'validFrom',
    label: 'Діє з',
    kind: FieldKind.date,
    required: true,
  ),
  const FieldMeta(
    name: 'validTo',
    label: 'Діє по',
    kind: FieldKind.date,
    hint: 'порожньо — до наступної версії',
  ),
  ?normValueField(norm),
  FieldMeta(
    name: 'status',
    label: 'Вид підстави',
    kind: FieldKind.enum_,
    required: true,
    enumValues: [
      for (final s in BasisKind.values)
        EnumValue(
          value: s.name,
          label: s.label,
          hint: switch (s) {
            BasisKind.enacted =>
              'Закон, постанова КМУ чи наказ прийнято: розрахунки беруть '
                  'версію на дати її дії',
            BasisKind.proposed =>
              'Проєкт ще не прийнято: версію видно для планування, '
                  'розрахунки її не беруть',
            BasisKind.clarification =>
              "Роз'яснення ДПС, Держстату чи експерта — допоміжне джерело: "
                  'розрахунки беруть його, доки немає версії акта',
          },
        ),
    ],
  ),
  const FieldMeta(
    name: 'act',
    label: 'Акт',
    kind: FieldKind.string,
    hint: 'Закон України від 03.12.2025 № 4695-IX',
  ),
  const FieldMeta(name: 'actDate', label: 'Дата акта', kind: FieldKind.date),
  const FieldMeta(
    name: 'legalRef',
    label: 'Стаття, пункт',
    kind: FieldKind.string,
    hint: 'ст. 8; ПКУ, п. 167.1',
  ),
  const FieldMeta(
    name: 'redaction',
    label: 'Редакція від',
    kind: FieldKind.date,
  ),
  const FieldMeta(name: 'note', label: 'Примітка', kind: FieldKind.text),
];

/// The editor of a cell in a list row, by the unit of its column.
FieldMeta normCellField(NormColumn c) => FieldMeta(
  name: c.name,
  label: c.label,
  kind: c.isFlag
      ? FieldKind.bool_
      : c.unit == NormUnit.month
      ? FieldKind.period
      : c.isText
      ? FieldKind.string
      : FieldKind.decimal,
  required: !c.isFlag,
);

/// The JSON of a list's rows as the code reads them: a flag as `true` /
/// `false`, a code or month as a string, any other cell as a number.
String normRowsJson(List<NormColumn> columns, List<JsonMap> rows) =>
    jsonEncode([
      for (final row in rows)
        {
          for (final c in columns)
            c.name: switch (row[c.name]) {
              final bool b => b,
              null when c.isFlag => false,
              final Object v when c.isText => v.toString().trim(),
              final num n => n,
              final Object v => _number(v.toString()),
              null => '',
            },
        },
    ]);

Object _number(String text) {
  final d = Decimal.tryParse(text.trim());
  if (d == null) return text.trim();
  return jsonDecode(d.normalize().toString()) as Object;
}

/// «Нова версія норми»: the dated version of [norm] that the accountant writes
/// in their layer, either from scratch or from [base] (F2 on a version: its
/// value and basis, and its date). Notes under the fields follow the typed
/// date: a built-in version of that date is overridden (it stays in the
/// history), and an accountant's version with the same key is replaced. A list
/// is edited as rows under the fields (Ins adds a row, Del removes it).
///
/// The write goes through the trial (`writeNormChange`): a version that touches
/// closed months asks first, with the months the server named. Ctrl+Enter
/// saves; a server error keeps the dialog open with the input. Pops the saved
/// version.
class NormVersionDialog extends StatefulWidget {
  const NormVersionDialog({
    super.key,
    required this.norm,
    required this.history,
    required this.write,
    this.base,
  });

  final NormInfo norm;

  /// The norm's versions (both layers): what a date overrides or replaces.
  final List<NormVersion> history;
  final NormVersion? base;
  final NormVersionWrite write;

  @override
  State<NormVersionDialog> createState() => _NormVersionDialogState();
}

class _NormVersionDialogState extends State<NormVersionDialog> {
  late final List<FieldMeta> _fields = normVersionFields(widget.norm);
  late final Map<String, Object?> _initial = {
    'status': (widget.base?.status ?? BasisKind.enacted).name,
    if (widget.base case final b?) ...{
      'validFrom': b.validFrom,
      'validTo': ?b.ownValidTo,
      if (!widget.norm.isList) 'value': b.value,
      if (b.act.isNotEmpty) 'act': b.act,
      'actDate': ?b.actDate,
      if (b.legalRef.isNotEmpty) 'legalRef': b.legalRef,
      'redaction': ?b.redaction,
    },
  };
  late final List<JsonMap> _rows = [
    for (final r in normRows(widget.base?.value ?? '[]')) {...r},
  ];
  late final String _rowsAtStart = normRowsJson(widget.norm.columns, _rows);
  final _rowsKey = GlobalKey<DsFieldRowsState>();

  static String _text(Map<String, Object?> values, String field) =>
      values[field]?.toString().trim() ?? '';

  static String? _opt(Map<String, Object?> values, String field) {
    final v = _text(values, field);
    return v.isEmpty ? null : v;
  }

  static BasisKind _status(Map<String, Object?> values) =>
      BasisKind.values.firstWhere(
        (s) => s.name == values['status'],
        orElse: () => BasisKind.enacted,
      );

  /// The version of [origin] of the typed date and basis: the write
  /// replaces the accountant's one, overrides the built-in one.
  NormVersion? _sameDate(Map<String, Object?> values, Origin origin) {
    final from = _opt(values, 'validFrom');
    if (from == null) return null;
    for (final v in widget.history) {
      if (v.validFrom == from &&
          v.origin == origin &&
          v.status == _status(values) &&
          !v.withdrawn) {
        return v;
      }
    }
    return null;
  }

  /// A list needs its rows (the empty date and value the dialog refuses as
  /// required).
  List<FieldMessage> _check(Map<String, Object?> values) => [
    if (widget.norm.isList && _rows.isEmpty)
      const FieldMessage(field: 'value', message: 'Додайте рядки переліку'),
  ];

  NormVersion _candidate(Map<String, Object?> values) => NormVersion(
    code: widget.norm.code,
    validFrom: _opt(values, 'validFrom')!,
    validTo: _opt(values, 'validTo'),
    value: widget.norm.isList
        ? normRowsJson(widget.norm.columns, _rows)
        : _text(values, 'value'),
    status: _status(values),
    legalRef: _text(values, 'legalRef'),
    act: _text(values, 'act'),
    actDate: _opt(values, 'actDate'),
    redaction: _opt(values, 'redaction'),
    note: _text(values, 'note'),
  );

  Future<NormVersion> _save(Map<String, Object?> values) async {
    final v = _candidate(values);
    final done = await writeNormChange(
      context,
      title: 'Записати версію в закритий період?',
      what:
          '«${widget.norm.label}» з ${Fmt.date(v.validFrom)}: '
          '${widget.norm.isList ? 'перелік, ${_rows.length} ${_rowsWord(_rows.length)}' : _valueText(v.value)}',
      confirmLabel: 'Записати',
      call: ({required trial, required confirm}) =>
          widget.write(v, trial: trial, confirm: confirm),
    );
    if (done == null) throw const SaveDeclined();
    return v;
  }

  /// The value as the card shows it (`9 000,00`, `22 %`, «так»).
  String _valueText(String value) => normValueLabel(widget.norm, value);

  static String _rowsWord(int n) {
    final tens = n % 100;
    if (tens >= 11 && tens <= 14) return 'рядків';
    return switch (n % 10) {
      1 => 'рядок',
      2 || 3 || 4 => 'рядки',
      _ => 'рядків',
    };
  }

  @override
  Widget build(BuildContext context) => FormDialog<NormVersion>(
    id: 'norm-version',
    title: 'Нова версія: ${widget.norm.label}',
    size: widget.norm.isList ? DialogSize.large : DialogSize.medium,
    fields: _fields,
    initial: _initial,
    autofocus: 'validFrom',
    check: _check,
    save: _save,
    outside: widget.norm.isList ? const {'value'} : const {},
    changed: () => normRowsJson(widget.norm.columns, _rows) != _rowsAtStart,
    below: _below,
  );

  /// Under the fields: the rows of a list, and what the typed date
  /// overrides or replaces.
  Widget _below(BuildContext context, FormDialogScope scope) {
    final overridden = _sameDate(scope.values, Origin.builtin);
    final replaced = _sameDate(scope.values, Origin.user);
    final rowsError = scope.fieldMessages['value'];
    void edit(void Function() change) {
      scope.edited('value');
      setState(change);
    }

    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (widget.norm.isList) ...[
          const SizedBox(height: DsSpace.md),
          SectionTitle.minor(
            AppCommands.byInput(
              context,
              keys:
                  'Рядки переліку (${AppCommands.createKey} — додати рядок, Del — видалити)',
              touch: 'Рядки переліку',
            ),
          ),
          const SizedBox(height: DsSpace.sm),
          DsFieldRows(
            key: _rowsKey,
            name: 'rows',
            rowCount: _rows.length,
            rowKey: (i) => identityHashCode(_rows[i]),
            expandCells: true,
            addKey: const Key('norm-rows-add'),
            onAdd: () => edit(() => _rows.add(<String, Object?>{})),
            onRemove: (i) => edit(() => _rows.removeAt(i)),
            cells: (context, i) => [
              for (final c in widget.norm.columns)
                Expanded(
                  child: FieldEditor(
                    meta: normCellField(c),
                    value: switch (_rows[i][c.name]) {
                      final bool b => b,
                      null => null,
                      final Object v => v.toString(),
                    },
                    onChanged: (value, _, {required commit}) =>
                        setState(() => _rows[i][c.name] = value),
                  ),
                ),
            ],
          ),
          if (rowsError != null)
            Padding(
              padding: const EdgeInsets.only(top: DsSpace.sm),
              child: Text(
                rowsError,
                key: const Key('norm-rows-error'),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ),
        ],
        if (overridden != null) ...[
          const SizedBox(height: DsSpace.md),
          NoticeBanner(
            key: const Key('norm-version-overrides'),
            tone: StatusTone.info,
            dense: true,
            text:
                'На ${Fmt.date(overridden.validFrom)} є вбудована '
                'версія (${overridden.display}): вона лишиться в '
                'історії, діятиме ваша. Повернути вбудовану — '
                '«Прийняти вбудовану» в історії норми.',
          ),
        ],
        if (replaced != null) ...[
          const SizedBox(height: DsSpace.md),
          NoticeBanner(
            key: const Key('norm-version-replaces'),
            tone: StatusTone.warning,
            dense: true,
            text:
                'Ваша версія з ${Fmt.date(replaced.validFrom)} '
                '(${replaced.display}) уже є — її буде замінено.',
          ),
        ],
      ],
    );
  }
}
