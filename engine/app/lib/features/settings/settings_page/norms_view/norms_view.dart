import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/format/formatters.dart';
import '../../../../core/format/search_text.dart';
import '../../../../core/models/models.dart';
import '../../../../core/ui/actions/app_action.dart';
import '../../../../core/ui/actions/push_page.dart';
import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/app_dialog/app_dialog.dart';
import '../../../../core/ui/dense_table/dense_table.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../../core/ui/list_builder/list_builder.dart';
import '../../../../shell/routes.dart';
import '../../settings_api.dart';
import 'norm_card_page/norm_card_page.dart';
import 'norm_version_dialog/norm_version_dialog.dart';

/// Whether [norm] matches the typed [query] by name or code, ignoring case and
/// the kind of apostrophe typed (`searchFold`).
bool normMatches(NormInfo norm, String query) =>
    searchContains(norm.label, query) || searchContains(norm.code, query);

/// «Норми законодавства»: one row per norm with its name, area, the value on
/// the «На дату» date (or «не діє», «не задано»), «діє з» and the basis of the
/// version in force, and the mark «ваша версія». The list is filtered by area
/// and by the typed name or code. Enter / F2 opens the norm card on the list
/// date, a page over the list ([NormCardPage]: the history of its versions; «←»
/// and Esc return to the same row); Ins adds a new version of the selected
/// norm.
///
/// [area] is the area the list opens filtered by (`&area=`, from a module's
/// section).
class NormsView extends ConsumerStatefulWidget {
  const NormsView({super.key, this.area});

  final String? area;

  @override
  ConsumerState<NormsView> createState() => _NormsViewState();
}

class _NormsViewState extends ConsumerState<NormsView> {
  late String? _area = widget.area;
  String? _date;
  String _query = '';
  final _table = FocusNode(debugLabel: 'norms-table');

  @override
  void dispose() {
    _table.dispose();
    super.dispose();
  }

  String get _onDate => _date ?? ref.read(settingsTodayProvider);

  Future<String?> _openCard(NormInfo norm) async {
    await pushPage<void>(context, AppRoutes.norm(norm.code, date: _onDate));
    return null;
  }

  Future<String?> _newVersion(NormInfo norm) async {
    final api = ref.read(settingsApiProvider);
    final history = await api.normVersions(norm.code, _onDate);
    if (!mounted) return null;
    final saved = await showAppDialog<NormVersion>(
      context,
      builder: (_) => NormVersionDialog(
        norm: norm,
        history: history,
        write: (v, {required trial, required confirm}) =>
            api.setNormVersion(v, trial: trial, confirm: confirm),
      ),
    );
    if (saved == null || !mounted) return null;
    ref
      ..invalidate(normsProvider)
      ..invalidate(normVersionsProvider)
      ..invalidate(normOnDateProvider);
    return 'Версію «${norm.label}» з ${Fmt.date(saved.validFrom)} збережено';
  }

  List<AppAction> _actions(NormInfo? selected) => [
    AppAction(
      id: 'open',
      label: 'Відкрити картку',
      icon: Icons.open_in_new,
      shortcut: AppCommands.open,
      enabled: selected != null,
      run: () => _openCard(selected!),
    ),
    AppAction(
      id: 'create',
      label: 'Нова версія',
      icon: Icons.add,
      shortcut: AppCommands.create,
      primary: true,
      enabled: selected != null && selected.canSet,
      disabledReason: selected?.setRefusal,
      run: () => _newVersion(selected!),
    ),
  ];

  @override
  Widget build(BuildContext context) {
    final String date = _date ?? ref.watch(settingsTodayProvider);
    final value = ref.watch(normsProvider(date));
    final scheme = Theme.of(context).colorScheme;
    final all = value.value ?? const <NormInfo>[];
    final areas = <String, String>{
      for (final n in all)
        if (n.group.isNotEmpty) n.group: n.groupLabel,
    };
    final area = areas.containsKey(_area) ? _area : null;
    return ListBuilder<NormInfo>(
      id: 'settings.norms',
      value: value.whenData(
        (list) => [
          for (final n in list)
            if ((area == null || n.group == area) && normMatches(n, _query)) n,
        ],
      ),
      onRetry: () => ref.invalidate(normsProvider(date)),
      rowKey: (n) => n.code,
      focusNode: _table,
      actions: _actions,
      emptyText: _query.isEmpty ? 'Норм немає' : 'Норм за «$_query» немає',
      filters: Wrap(
        spacing: DsSpace.md,
        runSpacing: DsSpace.md,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          SizedBox(
            width: 320,
            child: DsDropdownField<String?>(
              key: const Key('norms-area'),
              value: area,
              label: 'Ділянка',
              items: [
                const DropdownMenuItem(value: null, child: Text('Усі ділянки')),
                for (final e in areas.entries)
                  DropdownMenuItem(
                    value: e.key,
                    child: Text(e.value, overflow: TextOverflow.ellipsis),
                  ),
              ],
              onChanged: (v) => setState(() => _area = v),
            ),
          ),
          SizedBox(
            width: 280,
            child: DsSearchField(
              key: const Key('norms-search'),
              label: 'Пошук',
              hint: 'назва або код норми',
              list: _table,
              onChanged: (q) => setState(() => _query = q),
            ),
          ),
          SizedBox(
            width: DsForm.track,
            child: FieldEditor(
              key: const Key('norms-date'),
              meta: const FieldMeta(
                name: 'asOf',
                label: 'На дату',
                kind: FieldKind.date,
                required: true,
              ),
              value: date,
              onChanged: (v, _, {required commit}) {
                if (commit && v is String && v.isNotEmpty && v != date) {
                  setState(() => _date = v);
                }
              },
            ),
          ),
          ToolbarIconButton(
            tooltip: 'Оновити',
            icon: Icons.refresh,
            onPressed: () => ref.invalidate(normsProvider(date)),
          ),
        ],
      ),
      rowTextStyle: (context, n) => n.effective?.inForce == false
          ? TextStyle(
              color: scheme.onSurfaceVariant,
              fontStyle: FontStyle.italic,
            )
          : null,
      columns: [
        GridColumn(
          id: 'label',
          role: ColumnRole.name,
          label: 'Норма',
          value: (n) => n.label,
          flex: 5,
        ),
        GridColumn(
          id: 'groupLabel',
          label: 'Ділянка',
          value: (n) => n.groupLabel,
          flex: 3,
        ),
        GridColumn(
          id: 'value',
          // The value is as often words as an amount («лише на період
          // карантину…»), so the column gets a share of the width; a column
          // sized to the longest choice would leave only «Мінімал…» of the
          // norm's name.
          label: 'Значення на ${Fmt.date(date)}',
          value: (n) => n.effective?.shortLabel ?? '',
          flex: 3,
          tooltip: (n) => n.effective?.label ?? '',
        ),
        GridColumn(
          id: 'validFrom',
          role: ColumnRole.code,
          label: 'Діє з',
          value: (n) => Fmt.date(n.effective?.validFrom),
          sortValue: (n) => n.effective?.validFrom ?? '',
        ),
        GridColumn(
          id: 'basis',
          label: 'Підстава',
          value: (n) => n.effective?.basis ?? '',
          flex: 4,
        ),
        GridColumn(
          id: 'hasOwnVersion',
          role: ColumnRole.status,
          label: 'Ваша версія',
          value: (n) => n.hasOwnVersion ? 'так' : '',
          builder: (context, n) => n.hasOwnVersion
              ? const StatusBadge(
                  tone: StatusTone.info,
                  icon: Icons.person_outline,
                  label: 'ваша версія',
                  tooltip:
                      'Є версія, яку ви записали: вона діє замість вбудованої '
                      'на свої дати',
                )
              : const SizedBox.shrink(),
        ),
      ],
    );
  }
}
