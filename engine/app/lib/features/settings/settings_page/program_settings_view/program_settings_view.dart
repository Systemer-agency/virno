import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/format/formatters.dart';
import '../../../../core/format/search_text.dart';
import '../../../../core/models/models.dart';
import '../../../../core/providers.dart';
import '../../../../core/session.dart';
import '../../../../core/ui/actions/app_action.dart';
import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/app_dialog/app_dialog.dart';
import '../../../../core/ui/dense_table/dense_table.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/form_dialog/form_dialog.dart';
import '../../../../core/ui/list_builder/list_builder.dart';
import '../../../../core/ui_prefs.dart';
import '../../settings_api.dart';

/// «Налаштування програми»: program habits that no law prescribes (how many
/// days to search, when to warn), each with its value, default, bounds and
/// whether it was changed. The list is grouped by module; the description, the
/// level and who changed the value of the row under the cursor appear below the
/// table.
///
/// F2 / Enter change the value (in the editor for its unit, with the bounds in
/// its hint; the server rejects a value outside them under the field), Del
/// restores the default, and typing in «Пошук» (or directly in the table)
/// searches by name and code. [module] is the module the screen opens filtered
/// by (a section's «Налаштування програми» item, `&module=cash`); [setting] is
/// the code it opens on (an explanation card,
/// `&setting=cash.advance_report_window_days`).
///
/// Everyone can read. Writing needs the «Налаштування програми» right of the
/// «Налаштування обліку» brick; without it the commands are disabled with the
/// reason ([SettingsWriteAccess]).
class ProgramSettingsView extends ConsumerStatefulWidget {
  const ProgramSettingsView({super.key, this.module, this.setting});

  final String? module;
  final String? setting;

  @override
  ConsumerState<ProgramSettingsView> createState() =>
      _ProgramSettingsViewState();
}

class _ProgramSettingsViewState extends ConsumerState<ProgramSettingsView> {
  late String? _module = widget.module;
  late final _search = TextEditingController(text: widget.setting ?? '');
  final _table = FocusNode(debugLabel: 'program-settings-table');

  /// The row under the cursor: the panel under the table describes it.
  String? _selected;

  @override
  void dispose() {
    _search.dispose();
    _table.dispose();
    super.dispose();
  }

  /// The rows that pass the filter and the search, ordered by module and name.
  /// The same list is returned while neither the rows nor the filters change
  /// (so the table keeps its cursor).
  List<ProgramSetting> _filtered(
    List<ProgramSetting> all,
    String Function(ProgramSetting) moduleOf,
  ) {
    final q = searchFold(_search.text.trim());
    if (identical(all, _all) && q == _query && _module == _forModule) {
      return _rows;
    }
    _all = all;
    _query = q;
    _forModule = _module;
    final rows = [
      for (final s in all)
        if ((_module == null || s.module == _module) &&
            (q.isEmpty ||
                searchFold(s.label).contains(q) ||
                searchFold(s.description).contains(q) ||
                searchFold(s.code).contains(q)))
          s,
    ];
    rows.sort((a, b) {
      final m = compareUk(moduleOf(a), moduleOf(b));
      return m != 0 ? m : compareUk(a.label, b.label);
    });
    return _rows = rows;
  }

  List<ProgramSetting>? _all;
  String _query = '';
  String? _forModule;
  List<ProgramSetting> _rows = const [];

  /// Makes the panel follow [s], the row the cursor moved to, after the frame
  /// (the list asks for the actions while it builds).
  void _follow(ProgramSetting? s) {
    final code = s?.code;
    if (code == _selected) return;
    void apply() {
      if (mounted && code != _selected) setState(() => _selected = code);
    }

    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      SchedulerBinding.instance.addPostFrameCallback((_) => apply());
    } else {
      apply();
    }
  }

  /// Typing in the table searches (as in «Кадровий журнал»): a letter is
  /// appended to «Пошук», Backspace removes the last one, Esc clears it, and
  /// focus stays in the table.
  KeyEventResult _typeToSearch(KeyEvent event, int _) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isControlPressed ||
        AppCommands.primaryHeld ||
        keyboard.isAltPressed) {
      return KeyEventResult.ignored;
    }
    final text = _search.text;
    String? next;
    if (event.logicalKey == LogicalKeyboardKey.escape) {
      next = text.isEmpty ? null : '';
    } else if (event.logicalKey == LogicalKeyboardKey.backspace) {
      next = text.isEmpty ? null : text.substring(0, text.length - 1);
    } else {
      final ch = event.character;
      final code = ch == null || ch.runes.length != 1 ? null : ch.runes.single;
      // Printable only: Enter, Tab, Esc carry control characters.
      if (code != null && code >= 0x20 && code != 0x7f) next = text + ch!;
    }
    if (next == null) return KeyEventResult.ignored;
    setState(() => _search.text = next!);
    return KeyEventResult.handled;
  }

  String? get _org => ref.read(activeOrgIdProvider);

  /// Where a change to [s] is written: the organization for an
  /// organization-level setting, otherwise the database.
  String? _orgFor(ProgramSetting s) =>
      s.level == SettingLevel.organization ? _org : null;

  Future<String?> _edit(ProgramSetting s) async {
    final orgName = ref.read(activeOrganizationProvider).value?.name ?? '';
    final api = ref.read(settingsApiProvider);
    final saved = await showAppDialog<ProgramSetting>(
      context,
      builder: (_) => FormDialog<ProgramSetting>(
        id: 'program-setting',
        title: s.label,
        message: programSettingHint(s),
        fields: programSettingFields(s, orgName: orgName),
        initial: programSettingInitial(s, hasOrg: _org != null),
        saveLabel: 'Записати',
        save: (values) {
          final org = values['scope'] == SettingLevel.base.wire
              ? null
              : _orgFor(s);
          return api.setProgramSetting(
            s.code,
            programSettingValue(s, values['value']),
            org: org,
          );
        },
      ),
    );
    if (saved == null || !mounted) return null;
    ref.invalidate(programSettingsProvider);
    return '«${saved.label}»: ${saved.valueText}';
  }

  Future<String?> _reset(ProgramSetting s) async {
    final org = s.origin == SettingOrigin.organization ? _orgFor(s) : null;
    final saved = await ref
        .read(settingsApiProvider)
        .resetProgramSetting(s.code, org: org);
    if (!mounted) return null;
    ref.invalidate(programSettingsProvider);
    return '«${saved.label}»: повернуто типове — ${saved.valueText}';
  }

  List<AppAction> _actions(ProgramSetting? s, SettingsWriteAccess access) {
    _follow(s);
    final denied = access.granted ? null : access.reason;
    return [
      AppAction(
        id: 'open',
        label: 'Змінити',
        icon: DsIcons.edit,
        shortcut: AppCommands.open,
        primary: true,
        enabled: s != null && access.granted,
        disabledReason: s == null ? 'Немає вибраного налаштування' : denied,
        hint: 'Нове значення в межах, які показано в підказці поля',
        run: () => _edit(s!),
      ),
      AppAction(
        id: 'reset',
        label: 'Повернути типове',
        icon: DsIcons.restore,
        shortcut: AppCommands.markDeletion,
        enabled: s != null && s.changed && access.granted,
        disabledReason: s == null
            ? 'Немає вибраного налаштування'
            : (denied ?? 'Діє типове значення — повертати нічого'),
        hint: s == null ? null : 'Типове: ${s.defaultText}',
        confirm: s == null
            ? null
            : 'Повернути «${s.label}» типове значення ${s.defaultText}?',
        run: () => _reset(s!),
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final org = ref.watch(activeOrgIdProvider);
    final value = ref.watch(programSettingsProvider(org));
    final access =
        ref.watch(settingsWriteAccessProvider).value ??
        SettingsWriteAccess.unknown;
    final showCodes = ref.watch(
      interfacePrefsProvider.select((p) => p.showTechCodes),
    );
    final modules = {
      for (final m
          in ref.watch(systemInfoProvider).value?.modules ??
              const <ModuleInfo>[])
        m.code: m.label,
    };
    // The settings of the core go under their area («Загальні»): «Ядро» is a
    // word of the developers.
    String moduleLabel(ProgramSetting s) => s.module == _core
        ? (s.groupLabel.isEmpty ? 'Загальні' : s.groupLabel)
        : modules[s.module] ?? (s.groupLabel.isEmpty ? s.module : s.groupLabel);
    final present = <String, String>{
      for (final s in value.value ?? const <ProgramSetting>[])
        s.module: moduleLabel(s),
    };
    final rows = value.whenData((all) => _filtered(all, moduleLabel));
    final selected = rows.value?.where((s) => s.code == _selected).firstOrNull;
    final theme = Theme.of(context);
    return LayoutBuilder(
      builder: (context, constraints) {
        // A phone held on its side: the panel stands beside the list, not under
        // it, where it would leave the list no row.
        final beside =
            constraints.maxHeight < _lowBody &&
            constraints.maxWidth > constraints.maxHeight * 2;
        return Flex(
          direction: beside ? Axis.horizontal : Axis.vertical,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Expanded(
              child: ListBuilder<ProgramSetting>(
                id: 'settings.program',
                value: rows,
                focusNode: _table,
                onRetry: () => ref.invalidate(programSettingsProvider),
                rowKey: (s) => s.code,
                onKey: _typeToSearch,
                actions: (s) => _actions(s, access),
                emptyText: _search.text.trim().isEmpty
                    ? 'Налаштувань немає'
                    : 'Налаштувань не знайдено',
                rowTextStyle: (context, s) => s.changed
                    ? const TextStyle(fontWeight: DsFontWeight.strong)
                    : null,
                filters: Wrap(
                  spacing: DsSpace.md,
                  runSpacing: DsSpace.md,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    SizedBox(
                      width: 280,
                      child: DsSearchField(
                        key: const Key('program-settings-search'),
                        controller: _search,
                        list: _table,
                        hint: 'Пошук за назвою чи кодом',
                        onChanged: (_) => setState(() {}),
                        onClear: _search.text.isEmpty
                            ? null
                            : () => setState(_search.clear),
                      ),
                    ),
                    SizedBox(
                      width: 300,
                      child: DsDropdownField<String?>(
                        key: const Key('program-settings-module'),
                        value: present.containsKey(_module) ? _module : null,
                        label: 'Модуль',
                        items: [
                          const DropdownMenuItem(
                            value: null,
                            child: Text('Усі модулі'),
                          ),
                          for (final e
                              in present.entries.toList()
                                ..sort((a, b) => a.value.compareTo(b.value)))
                            DropdownMenuItem(
                              value: e.key,
                              child: Text(
                                e.value,
                                overflow: TextOverflow.ellipsis,
                              ),
                            ),
                        ],
                        onChanged: (m) => setState(() => _module = m),
                      ),
                    ),
                    if (!access.granted)
                      StatusBadge(
                        key: const Key('program-settings-read-only'),
                        tone: StatusTone.info,
                        icon: DsIcons.lock,
                        label: 'Лише перегляд',
                        tooltip: access.reason,
                      ),
                  ],
                ),
                columns: [
                  GridColumn(
                    id: 'module',
                    label: 'Модуль',
                    value: moduleLabel,
                    flex: 2,
                  ),
                  GridColumn(
                    id: 'label',
                    label: 'Налаштування',
                    // The description is shown in the panel under the list: a
                    // tooltip would also become the first line of the cell for a
                    // screen reader and an agent.
                    value: (s) => s.label,
                    flex: 5,
                  ),
                  GridColumn(
                    role: ColumnRole.code,
                    id: 'value',
                    label: 'Значення',
                    value: (s) => s.valueText,
                  ),
                  GridColumn(
                    role: ColumnRole.code,
                    id: 'default',
                    label: 'Типове',
                    value: (s) => s.defaultText,
                  ),
                  GridColumn(
                    id: 'bounds',
                    label: 'Межі',
                    value: (s) => s.boundsText,
                  ),
                  GridColumn(
                    role: ColumnRole.status,
                    id: 'state',
                    label: 'Стан',
                    value: (s) => s.changed ? s.originLabel : 'Типове',
                    builder: (context, s) => s.changed
                        ? StatusBadge(
                            tone: StatusTone.warning,
                            icon: DsIcons.write,
                            label: s.originLabel,
                            tooltip: changedText(s),
                          )
                        : Text(
                            'Типове',
                            style: TextStyle(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                  ),
                  if (showCodes)
                    GridColumn(
                      id: 'code',
                      label: 'Код',
                      value: (s) => s.code,
                      flex: 3,
                    ),
                ],
              ),
            ),
            Padding(
              padding: EdgeInsets.fromLTRB(
                beside ? 0 : DsPage.gutter,
                DsSpace.md,
                DsPage.gutter,
                DsPage.gutter,
              ),
              // The panel scrolls in its share of the body, the list keeps the
              // rest.
              child: ConstrainedBox(
                constraints: beside
                    ? BoxConstraints(
                        maxWidth: constraints.maxWidth * _panelShare,
                      )
                    : BoxConstraints(
                        maxHeight: constraints.maxHeight * _panelShare,
                      ),
                child: SingleChildScrollView(child: _Panel(setting: selected)),
              ),
            ),
          ],
        );
      },
    );
  }

  /// Below this height of the body the panel stands beside the list.
  static const double _lowBody = 300;

  /// The largest share of the body that the panel takes.
  static const _panelShare = 0.4;
}

/// The module of the core settings (`attachment.max_kb`).
const _core = 'engine';

/// Who changed the value of [s] and when: «Змінив Іван Петренко
/// 23.11.2026 10:15»; empty for the default.
String changedText(ProgramSetting s) {
  if (!s.changed) return '';
  final when = s.updatedAt == null ? '' : ' ${Fmt.dateTime(s.updatedAt)}';
  final who = s.updatedBy == null || s.updatedBy!.isEmpty
      ? ''
      : ' (${s.updatedBy})';
  return 'Змінено$when$who';
}

/// The panel under the list: the description of the setting under the
/// cursor, its default, bounds and level, and who changed it.
class _Panel extends StatelessWidget {
  const _Panel({required this.setting});

  final ProgramSetting? setting;

  @override
  Widget build(BuildContext context) {
    final s = setting;
    if (s == null) {
      return const TitledCard(
        key: Key('program-setting-panel'),
        title: 'Налаштування',
        child: Text('Виберіть налаштування в списку.'),
      );
    }
    return TitledCard(
      key: const Key('program-setting-panel'),
      title: s.label,
      subtitle: s.groupLabel.isEmpty ? null : s.groupLabel,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            s.description,
            key: const Key('program-setting-description'),
            semanticsLabel: s.description,
          ),
          const SizedBox(height: DsSpace.md),
          KeyValueList(
            semanticsId: 'program-setting',
            layout: KeyValueLayout.wrap,
            items: [
              KeyValue('Значення', s.valueText, id: 'value', emphasis: true),
              KeyValue('Типове', s.defaultText, id: 'default'),
              if (s.boundsText.isNotEmpty)
                KeyValue('Межі', s.boundsText, id: 'bounds'),
              KeyValue('Діє', levelText(s), id: 'level'),
              KeyValue(
                'Стан',
                s.changed ? changedText(s) : 'Діє типове значення',
                id: 'state',
              ),
            ],
          ),
        ],
      ),
    );
  }
}

/// Where the value applies: «для всієї бази», «для кожної організації
/// окремо (якщо не змінено — значення бази)».
String levelText(ProgramSetting s) => switch (s.level) {
  SettingLevel.base => 'для всієї бази',
  SettingLevel.organization =>
    'для кожної організації окремо; без свого значення — значення бази',
};

/// The text above the fields of the editor: what the setting affects, its
/// default and its bounds.
String programSettingHint(ProgramSetting s) {
  final bounds = s.boundsText;
  return [
    s.description,
    'Типове: ${s.defaultText}.${bounds.isEmpty ? '' : ' Межі: $bounds.'}',
  ].join('\n\n');
}

/// The editor fields for [s]: the value in the editor for its unit and, for an
/// organization-level setting, where the value is written ([orgName] is the
/// active organization).
List<FieldMeta> programSettingFields(
  ProgramSetting s, {
  required String orgName,
}) => [
  FieldMeta(
    name: 'value',
    label: 'Значення',
    kind: switch (s.unit) {
      SettingUnit.flag => FieldKind.bool_,
      SettingUnit.choice => FieldKind.enum_,
      SettingUnit.daysList => FieldKind.string,
      SettingUnit.days ||
      SettingUnit.months ||
      SettingUnit.count ||
      SettingUnit.kilobytes ||
      SettingUnit.percent => FieldKind.int_,
    },
    required: s.unit != SettingUnit.flag,
    enumValues: [
      for (final c in s.choices) EnumValue(value: c.code, label: c.label),
    ],
    hint: switch (s.unit) {
      SettingUnit.daysList =>
        'Дні через кому, за зростанням (${s.boundsText}): '
            '${s.defaultText}',
      SettingUnit.flag || SettingUnit.choice => null,
      SettingUnit.days ||
      SettingUnit.months ||
      SettingUnit.count ||
      SettingUnit.kilobytes ||
      SettingUnit.percent => [
        s.boundsText,
        if (s.unitLabel.isNotEmpty) 'одиниця — ${s.unitLabel}',
      ].where((p) => p.isNotEmpty).join('; '),
    },
  ),
  if (s.level == SettingLevel.organization && orgName.isNotEmpty)
    FieldMeta(
      name: 'scope',
      label: 'Діє',
      kind: FieldKind.enum_,
      required: true,
      enumValues: [
        EnumValue(
          value: SettingLevel.organization.wire,
          label: 'Для організації «$orgName»',
        ),
        EnumValue(
          value: SettingLevel.base.wire,
          label: 'Для всієї бази (організації без свого значення)',
        ),
      ],
    ),
];

/// The initial values of the editor for [s]: the current value in the form the
/// editor of its unit holds it.
Map<String, Object?> programSettingInitial(
  ProgramSetting s, {
  required bool hasOrg,
}) => {
  'value': switch (s.unit) {
    SettingUnit.daysList => switch (s.value) {
      final List<Object?> l => l.join(', '),
      final v => '$v',
    },
    SettingUnit.days ||
    SettingUnit.months ||
    SettingUnit.count ||
    SettingUnit.kilobytes ||
    SettingUnit.percent ||
    SettingUnit.flag ||
    SettingUnit.choice => s.value,
  },
  if (s.level == SettingLevel.organization && hasOrg)
    'scope': s.origin == SettingOrigin.base
        ? SettingLevel.base.wire
        : SettingLevel.organization.wire,
};

/// Converts the editor value to what `settings.set` takes: a whole number, a
/// flag, a variant code or a list of days. Text that is not a number is sent as
/// typed, so the server reports the error under the field.
Object? programSettingValue(ProgramSetting s, Object? edited) {
  int? whole(Object? v) => switch (v) {
    final int n => n,
    final num n when n == n.roundToDouble() => n.toInt(),
    final Object v => int.tryParse('$v'.replaceAll(RegExp(r'\s'), '')),
    null => null,
  };
  switch (s.unit) {
    case SettingUnit.flag:
      return edited == true;
    case SettingUnit.choice:
      return edited?.toString();
    case SettingUnit.daysList:
      final parts = '${edited ?? ''}'
          .split(RegExp(r'[,;]'))
          .map((p) => p.trim())
          .where((p) => p.isNotEmpty)
          .toList();
      final numbers = [for (final p in parts) whole(p)];
      return numbers.contains(null) ? edited : numbers;
    case SettingUnit.days ||
        SettingUnit.months ||
        SettingUnit.count ||
        SettingUnit.kilobytes ||
        SettingUnit.percent:
      return whole(edited) ?? edited;
  }
}
