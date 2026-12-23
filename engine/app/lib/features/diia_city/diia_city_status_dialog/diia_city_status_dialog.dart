import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/rpc/rpc_client.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../diia_city_api.dart';

/// Opens «Статус резидента Дія Сіті: новий запис» for [org]: a new
/// `diia_city_status` record after [current] (the record in force, or none), or
/// an edit of a saved [record] (a record with the same «Діє з» replaces it).
/// Returns `true` if the record was saved.
Future<bool> showDiiaCityStatusDialog(
  BuildContext context, {
  required String org,
  DiiaCityStatus? current,
  DiiaCityStatus? record,
  String? today,
}) async =>
    await showAppDialog<DiiaCityStatus>(
      context,
      builder: (_) => DiiaCityStatusDialog(
        org: org,
        current: current,
        record: record,
        today: today,
      ),
    ) !=
    null;

/// A Дія Сіті resident status record: the event (набуття статусу, зміна режиму,
/// втрата статусу), the date from which the record is in force, the date of the
/// entry in the register, the profit tax regime and the flags for qualified
/// income, for the status under ч. 3 ст. 5, and for also being a Дефенс Сіті
/// resident. The fields and their labels come from the model
/// (`meta.infoRegisters`); the server checks the record
/// (`org.diiaCityStatus.set`), and its field errors appear under the fields.
/// The event is the dialog's own choice; the record's fields are on a
/// [FormBuilder]. Enter moves to the next field, Ctrl+Enter is «Записати».
class DiiaCityStatusDialog extends ConsumerStatefulWidget {
  const DiiaCityStatusDialog({
    super.key,
    required this.org,
    this.current,
    this.record,
    this.today,
  });

  final String org;

  /// The record in force (a new record starts from it).
  final DiiaCityStatus? current;

  /// A saved record to change (its «Діє з» is kept).
  final DiiaCityStatus? record;

  /// The working date: the default «Діє з» of a new record.
  final String? today;

  @override
  ConsumerState<DiiaCityStatusDialog> createState() =>
      _DiiaCityStatusDialogState();
}

/// «Діє з» is a field of the call, not of the register value.
const _validFromField = FieldMeta(
  name: 'validFrom',
  label: 'Діє з',
  kind: FieldKind.date,
  required: true,
  hint: 'Дата, з якої діє запис: набуття статусу, перехід на інший режим, втрата статусу',
);

class _DiiaCityStatusDialogState extends ConsumerState<DiiaCityStatusDialog> {
  late DiiaCityEvent _event;
  late final Map<String, Object?> _initial;

  bool get _editing => widget.record != null;

  @override
  void initState() {
    super.initState();
    final rec = widget.record;
    final cur = widget.current;
    if (rec != null) {
      _event = DiiaCityEvent.of(rec, cur);
      _initial = {
        'event': _event.name,
        'validFrom': rec.validFrom,
        'statusDate': rec.statusDate,
        'profitRegime': rec.profitRegime,
        'qualifiedIncomeOk': rec.qualifiedIncomeOk,
        'startup': rec.startup,
        'defenceCity': rec.defenceCity,
      };
    } else {
      final resident = cur != null && cur.resident;
      _event = resident ? DiiaCityEvent.regime : DiiaCityEvent.acquire;
      _initial = {
        'event': _event.name,
        // When the status is being acquired, «Діє з» follows the date of the
        // entry in the register.
        'validFrom': resident ? widget.today : null,
        'statusDate': resident ? cur.statusDate : null,
        // A change of regime proposes the other regime.
        'profitRegime': resident && !cur.special
            ? profitRegimeSpecial
            : profitRegimeGeneral,
        'qualifiedIncomeOk': cur?.qualifiedIncomeOk ?? true,
        // The flags of the record in force carry over until they are cleared.
        'startup': cur?.startup ?? false,
        'defenceCity': cur?.defenceCity ?? false,
      };
    }
  }

  static String? _text(Map<String, Object?> values, String name) =>
      switch (values[name]) {
        final String v when v.isNotEmpty => v,
        _ => null,
      };

  /// Handles a typed value: the event rebuilds the fields (a change of regime
  /// keeps the entry date of the record in force); when acquiring, «Діє з»
  /// follows the entry date until it is typed separately.
  void _onEdited(
    String field,
    Map<String, Object?> before,
    Map<String, Object?> values,
    void Function(String field, Object? value) set,
  ) {
    if (field == 'event') {
      final e = DiiaCityEvent.values
          .where((e) => e.name == values['event'])
          .firstOrNull;
      if (e == null || e == _event) return;
      setState(() => _event = e);
      final cur = widget.current;
      if (e == DiiaCityEvent.regime && cur != null && cur.resident) {
        set('statusDate', cur.statusDate);
      }
      if (e == DiiaCityEvent.acquire && _text(values, 'validFrom') == null) {
        set('validFrom', _text(values, 'statusDate'));
      }
      return;
    }
    if (field == 'statusDate' && _event == DiiaCityEvent.acquire) {
      final validFrom = _text(values, 'validFrom');
      if (validFrom == null || validFrom == _text(before, 'statusDate')) {
        set('validFrom', _text(values, 'statusDate'));
      }
    }
  }

  DiiaCityStatus _valueOf(Map<String, Object?> v) {
    final resident = _event != DiiaCityEvent.loss;
    return DiiaCityStatus(
      validFrom: _text(v, 'validFrom'),
      resident: resident,
      statusDate: resident ? _text(v, 'statusDate') : null,
      profitRegime: resident
          ? (_text(v, 'profitRegime') ?? profitRegimeGeneral)
          : profitRegimeGeneral,
      qualifiedIncomeOk: resident && v['qualifiedIncomeOk'] == true,
      startup: resident && v['startup'] == true,
      defenceCity: resident && v['defenceCity'] == true,
    );
  }

  /// The date of the entry an acquisition needs, with the text of the
  /// dialog («Діє з» is required).
  List<FieldMessage> _check(Map<String, Object?> values) => [
    if (_event == DiiaCityEvent.acquire && _text(values, 'statusDate') == null)
      const FieldMessage(
        field: 'statusDate',
        message:
            'Вкажіть дату внесення організації до реєстру резидентів Дія '
            'Сіті',
      ),
  ];

  Future<DiiaCityStatus> _save(Map<String, Object?> values) async {
    final value = _valueOf(values);
    final warnings = await ref
        .read(diiaCityApiProvider)
        .setStatus(widget.org, value);
    // The record is already saved; the accountant reads the warnings of the
    // profile rules, which say what to check, before the dialog closes.
    if (mounted) {
      await showServerNoticesDialog(
        context,
        title: 'Статус Дія Сіті записано з попередженнями',
        notices: warnings,
      );
    }
    return value;
  }

  String get _note => switch (_event) {
    DiiaCityEvent.acquire =>
      'Пільгові ставки ПДФО 5 % і мінімальний ЄСВ — з місяця, наступного за '
          'місяцем набуття статусу; рік набуття і наступний — перехідний '
          'період (пп. 170.14¹.6 ПКУ).',
    DiiaCityEvent.regime =>
      'Особливі умови — податок на виведений капітал (п. 141.10 ПКУ) з дати '
          'переходу; загальні умови — податок з фінансового результату '
          '(ст. 134 ПКУ).',
    DiiaCityEvent.loss =>
      'З цієї дати організація не резидент: зарплата — на загальних '
          'підставах, податок на прибуток — за ст. 134 ПКУ.',
  };

  /// The record's fields for the event, with labels and regimes from the
  /// register's model ([model]; the fallbacks are used until it loads).
  List<FieldMeta> _fieldsOf(List<FieldMeta> model) {
    FieldMeta meta(String name, FieldMeta fallback) =>
        model.where((f) => f.name == name).firstOrNull ?? fallback;
    final resident = _event != DiiaCityEvent.loss;
    return [
      FieldMeta(
        name: 'event',
        label: 'Подія',
        kind: FieldKind.enum_,
        required: true,
        readOnly: _editing,
        enumValues: [
          for (final e in DiiaCityEvent.values)
            EnumValue(value: e.name, label: e.label),
        ],
      ),
      if (resident)
        meta(
          'statusDate',
          const FieldMeta(
            name: 'statusDate',
            label: 'Дата внесення до реєстру резидентів Дія Сіті',
            kind: FieldKind.date,
          ),
        ).copyWith(readOnly: _event == DiiaCityEvent.regime),
      _validFromField.copyWith(readOnly: _editing),
      if (resident)
        meta(
          'profitRegime',
          FieldMeta(
            name: 'profitRegime',
            label: 'Режим оподаткування прибутку',
            kind: FieldKind.enum_,
            enumValues: [
              EnumValue(value: profitRegimeGeneral, label: 'Загальні умови'),
              EnumValue(value: profitRegimeSpecial, label: 'Особливі умови'),
            ],
          ),
        ),
      if (resident)
        meta(
          'qualifiedIncomeOk',
          const FieldMeta(
            name: 'qualifiedIncomeOk',
            label: 'Частку кваліфікованих доходів дотримано',
            kind: FieldKind.bool_,
          ),
        ),
      if (resident)
        meta(
          'startup',
          const FieldMeta(
            name: 'startup',
            label: 'Статус набуто за ч. 3 ст. 5',
            kind: FieldKind.bool_,
          ),
        ),
      if (resident)
        meta(
          'defenceCity',
          const FieldMeta(
            name: 'defenceCity',
            label: 'Одночасно резидент Дефенс Сіті',
            kind: FieldKind.bool_,
          ),
        ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final model = ref.watch(diiaCityStatusFieldsProvider).value ?? const [];
    final cur = widget.current;
    return FormDialog<DiiaCityStatus>(
      id: 'diia-status',
      title: _editing
          ? 'Статус резидента Дія Сіті: запис з ${Fmt.date(widget.record!.validFrom ?? '')}'
          : 'Статус резидента Дія Сіті: новий запис',
      size: DialogSize.large,
      fields: _fieldsOf(model),
      initial: _initial,
      autofocus: _editing ? 'profitRegime' : 'event',
      onEdited: _onEdited,
      check: _check,
      save: _save,
      header: cur != null && cur.validFrom != null && !_editing
          ? Text(
              'Чинний запис з ${Fmt.date(cur.validFrom!)}: '
              '${cur.resident ? 'резидент з ${Fmt.date(cur.statusDate ?? '')}, ${enumLabelOf(model, 'profitRegime', cur.profitRegime)}' : 'не резидент'}',
              key: const Key('diia-status-current'),
              style: DsText.caption(context),
            )
          : null,
      below: (context, _) => Padding(
        padding: const EdgeInsets.only(top: DsSpace.md),
        child: Text(
          _note,
          key: const Key('diia-status-note'),
          style: DsText.muted(context),
        ),
      ),
    );
  }
}
