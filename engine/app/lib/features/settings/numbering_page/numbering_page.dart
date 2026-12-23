import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/search_text.dart';
import '../../../core/models/models.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../numbering_api.dart';

/// «Нумерація документів» (Адміністрування): for every kind of document of the
/// organization in a year, the last number the program gave, «Початковий номер»
/// and the number of the next new document. An accountant who moves from BAS in
/// the middle of a year continues its numbering, for example «Прибуткові касові
/// ордери» from 458; the check for gaps in the numbering counts from that
/// number (the numbers below it were given in BAS).
///
/// F2 / Enter opens «Змінити початковий номер» for the kind under the cursor (a
/// `FormDialog`: the number, with a server rejection shown under the field).
/// Typing in «Пошук» (or directly in the table) searches by name and prefix.
/// «Рік» is the numbering year, at first the year of the working period.
/// Everyone can view; setting the start number needs the accounting setup right
/// ([NumberingWriteAccess]).
class NumberingPage extends ConsumerStatefulWidget {
  const NumberingPage({super.key, this.year});

  /// The year the page opens on (`?year=2026`); `null` means the year of the
  /// working period.
  final int? year;

  /// The address of the page (the item «Нумерація документів» of
  /// «Адміністрування», `admin.numbering` of the server).
  static const route = '/settings/numbering';

  @override
  ConsumerState<NumberingPage> createState() => _NumberingPageState();
}

class _NumberingPageState extends ConsumerState<NumberingPage> {
  late int _year = widget.year ?? ref.read(workingPeriodProvider).year;
  final _search = TextEditingController();
  final _table = FocusNode(debugLabel: 'numbering-table');

  @override
  void dispose() {
    _search.dispose();
    _table.dispose();
    super.dispose();
  }

  List<NumberingRow> _filtered(List<NumberingRow> all) {
    final q = searchFold(_search.text.trim());
    if (q.isEmpty) return all;
    return [
      for (final r in all)
        if (searchFold('${r.label} ${r.prefix}').contains(q)) r,
    ];
  }

  /// Typing in the table searches, as in «Налаштування програми»: a letter is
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

  Future<String?> _edit(String org, NumberingRow row) async {
    final api = ref.read(numberingApiProvider);
    final saved = await showAppDialog<NumberingRow>(
      context,
      builder: (_) => FormDialog<NumberingRow>(
        id: 'numbering-start',
        title: 'Початковий номер: ${row.label}',
        message: startMessage(row, _year),
        fields: const [
          FieldMeta(
            name: 'start',
            label: 'Початковий номер',
            kind: FieldKind.int_,
            required: true,
            hint: 'Наступний новий документ отримає цей номер',
          ),
        ],
        initial: {'start': row.start ?? (row.last ?? 0) + 1},
        saveLabel: 'Записати',
        save: (values) => api.setStart(
          org,
          row.type,
          _year,
          int.tryParse('${values['start'] ?? ''}'.trim()) ?? 0,
        ),
      ),
    );
    if (saved == null || !mounted) return null;
    ref.invalidate(numberingProvider);
    return '«${saved.label}» за $_year рік: наступний номер ${saved.next}';
  }

  List<AppAction> _actions(
    String? org,
    NumberingRow? row,
    NumberingWriteAccess access,
  ) => [
    AppAction(
      id: 'open',
      label: 'Змінити початковий номер',
      icon: Icons.edit_outlined,
      shortcut: AppCommands.open,
      primary: true,
      enabled: org != null && row != null && access.granted,
      disabledReason: row == null
          ? 'Немає вибраного виду документа'
          : (access.granted ? null : access.reason),
      hint: 'Номер, з якого програма продовжить нумерацію цього року',
      run: () => _edit(org!, row!),
    ),
  ];

  @override
  Widget build(BuildContext context) {
    final org = ref.watch(activeOrgIdProvider);
    final access =
        ref.watch(numberingWriteAccessProvider).value ??
        NumberingWriteAccess.unknown;
    final value = org == null
        ? const AsyncValue<List<NumberingRow>>.data([])
        : ref.watch(numberingProvider((org: org, year: _year)));
    final rows = value.whenData(_filtered);
    final now = ref.watch(workingPeriodProvider).year;
    final years = {for (var y = now - 3; y <= now + 1; y++) y, _year}.toList()
      ..sort();
    return PageFrame(
      title: 'Нумерація документів',
      child: ListBuilder<NumberingRow>(
        id: 'settings.numbering',
        value: rows,
        focusNode: _table,
        onRetry: () => ref.invalidate(numberingProvider),
        rowKey: (r) => r.type,
        onKey: _typeToSearch,
        actions: (r) => _actions(org, r, access),
        emptyText: _search.text.trim().isEmpty
            ? 'Видів документів немає'
            : 'Видів документів не знайдено',
        rowTextStyle: (context, r) => r.start != null
            ? const TextStyle(fontWeight: DsFontWeight.strong)
            : null,
        filters: Wrap(
          spacing: DsSpace.md,
          runSpacing: DsSpace.md,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            SizedBox(
              width: 120,
              child: DsDropdownField<int>(
                key: const Key('numbering-year'),
                value: _year,
                label: 'Рік',
                items: [
                  for (final y in years)
                    DropdownMenuItem(value: y, child: Text('$y')),
                ],
                onChanged: (y) {
                  if (y != null) setState(() => _year = y);
                },
              ),
            ),
            SizedBox(
              width: 280,
              child: DsSearchField(
                key: const Key('numbering-search'),
                controller: _search,
                list: _table,
                hint: 'Пошук за видом документа',
                onChanged: (_) => setState(() {}),
                onClear: _search.text.isEmpty
                    ? null
                    : () => setState(_search.clear),
              ),
            ),
            if (!access.granted)
              StatusBadge(
                key: const Key('numbering-read-only'),
                tone: StatusTone.info,
                icon: Icons.lock_outline,
                label: 'Лише перегляд',
                tooltip: access.reason,
              ),
          ],
        ),
        columns: [
          GridColumn(
            id: 'label',
            label: 'Вид документа',
            value: (r) => r.label,
            flex: 4,
          ),
          GridColumn(
            role: ColumnRole.code,
            id: 'last',
            label: 'Останній номер',
            value: (r) => r.lastText,
            sortValue: (r) => r.last ?? 0,
          ),
          GridColumn(
            role: ColumnRole.code,
            id: 'start',
            label: 'Початковий номер',
            value: (r) => r.startText,
            sortValue: (r) => r.start ?? 0,
          ),
          GridColumn(
            role: ColumnRole.code,
            id: 'next',
            label: 'Наступний номер',
            value: (r) => r.next,
          ),
        ],
      ),
    );
  }
}

/// The text of the dialog «Початковий номер» of [row] in [year]: what it
/// does and what number it must be.
String startMessage(NumberingRow row, int year) => [
  'Наступний новий документ «${row.label}» за $year рік отримає номер '
      '${row.prefix}…, з якого ви продовжуєте нумерацію (наприклад, після '
      'перенесення обліку з BAS посеред року). Перевірка пропусків у '
      'нумерації рахує від нього.',
  if (row.lastText case final last when last.isNotEmpty)
    'Номер має бути більшим за кожен номер, який уже має документ цього '
        'року (останній — $last).',
].join(' ');
