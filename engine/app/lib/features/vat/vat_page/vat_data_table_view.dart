import '../../../core/ui/tab_order.dart';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/meta.dart';
import '../../../core/models/server_enums.g.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/format/formatters.dart';
import '../../../core/server_permits.dart';
import '../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../vat_api.dart';
import '../vat_models.dart';
import 'vat_tab_body.dart';

/// Checks the format of a code the way the server does (`vat.dataTable.set`
/// answers 1001 otherwise); returns an error message or `null`.
String? dataCodeError(DataCodeKind kind, String code) {
  final c = code.trim();
  if (c.isEmpty) return 'Введіть код';
  final digits = RegExp(r'^\d+$');
  switch (kind) {
    case DataCodeKind.uktzed:
      final ok = c.contains('.')
          ? c.split('.').length <= 4 && c.split('.').every(digits.hasMatch)
          : digits.hasMatch(c) && c.length >= 4 && c.length <= 10;
      return ok
          ? null
          : 'Код УКТ ЗЕД має містити 4–10 цифр, код ДКПП — групи цифр через '
                'крапку';
    case DataCodeKind.kved:
      return RegExp(r'^\d{2}\.\d{1,2}$').hasMatch(c)
          ? null
          : 'Код КВЕД має вигляд 46.90';
  }
}

/// «Таблиця даних платника ПДВ»: the УКТЗЕД/ДКПП codes of the goods and
/// services the payer supplies and the КВЕД codes of its activities. The ЄРПН
/// simulator suspends a large tax invoice when a code is missing, so updating
/// the table (and then submitting an explanation) resolves the suspension.
///
/// Keys: Enter in «Код» adds the code, Ins in the table moves to the code
/// field, Del removes the selected code, Ctrl+S saves.
class VatDataTableView extends ConsumerStatefulWidget {
  const VatDataTableView({super.key, required this.org});

  final String org;

  @override
  ConsumerState<VatDataTableView> createState() => _VatDataTableViewState();
}

class _VatDataTableViewState extends ConsumerState<VatDataTableView> {
  /// The code typed into «Код».
  String _code = '';

  /// The codes added so far: each added code starts «Код» afresh (a text
  /// field keeps what is typed into it against a value put from outside).
  int _added = 0;
  final _codeFocus = FocusNode(debugLabel: 'data-table-code');
  final _tableKey = GlobalKey<DenseTableState<DataCode>>();
  DataCodeKind _kind = DataCodeKind.uktzed;

  /// Edited copy of the table; `null` until loaded.
  List<DataCode>? _codes;
  String? _updatedAt;
  bool _dirty = false;
  String? _inputError;
  Object? _saveError;

  /// The selected row of the table.
  int _selected = 0;

  @override
  void dispose() {
    _codeFocus.dispose();
    super.dispose();
  }

  void _add() {
    final codes = _codes;
    if (codes == null) return;
    final code = _code.trim();
    final error = dataCodeError(_kind, code);
    if (error != null) {
      setState(() => _inputError = error);
      return;
    }
    final entry = DataCode(kind: _kind.wire, code: code);
    if (codes.contains(entry)) {
      setState(() => _inputError = 'Код $code уже є в таблиці');
      return;
    }
    setState(() {
      _codes = [...codes, entry]..sort(_order);
      _dirty = true;
      _inputError = null;
      _code = '';
      _added++;
    });
    _codeFocus.requestFocus();
  }

  static int _order(DataCode a, DataCode b) {
    // УКТЗЕД first, then КВЕД (as the server lists them), codes ascending.
    final k = b.kind.compareTo(a.kind);
    return k != 0 ? k : a.code.compareTo(b.code);
  }

  void _remove(int index) {
    final codes = _codes;
    if (codes == null || index < 0 || index >= codes.length) return;
    setState(() {
      _codes = [...codes]..removeAt(index);
      _dirty = true;
    });
  }

  /// «Записати»: shows a snack on success; a rejection (1001 with the paths of
  /// the rows) stays in the banner over the table, and the changes are kept.
  Future<String?> _save() async {
    final codes = _codes;
    if (codes == null) return null;
    setState(() => _saveError = null);
    try {
      final saved = await ref
          .read(vatApiProvider)
          .saveDataTable(widget.org, codes);
      if (!mounted) return null;
      setState(() {
        _codes = [...saved.codes];
        _updatedAt = saved.updatedAt;
        _dirty = false;
      });
      ref.invalidate(vatDataTableProvider(widget.org));
      return 'Таблицю даних записано';
    } on Object catch (e) {
      if (mounted) setState(() => _saveError = e);
      return null;
    }
  }

  void _revert(VatDataTable loaded) => setState(() {
    _codes = [...loaded.codes];
    _updatedAt = loaded.updatedAt;
    _dirty = false;
    _saveError = null;
  });

  /// Whether the table may be written (`vat.dataTable.set` for the caller):
  /// without the right «Додати», «Записати», Ins and Del are disabled with
  /// the reason of the server. Read in build.
  Permit get _write => methodPermit(ref, VatMethods.dataTableSet);

  List<AppAction> get _actions => [
    AppAction(
      id: 'add',
      label: 'Додати',
      icon: Icons.add,
      hint: AppCommands.byInput(
        context,
        keys: 'Додати код у таблицю (Enter у полі «Код»)',
        touch: 'Додати код у таблицю',
      ),
      enabled: _write.isAllowed,
      disabledReason: _write.reason,
      run: () async {
        _add();
        return null;
      },
    ),
    AppAction(
      id: 'save',
      label: 'Записати',
      icon: Icons.save_outlined,
      shortcut: AppCommands.save,
      primary: true,
      enabled: _write.isAllowed && _dirty,
      disabledReason: _write.reason ?? 'Змін немає',
      run: _save,
    ),
  ];

  /// The keys of the table: Ins goes to the code field, Del removes the
  /// selected code. They need no separate buttons: «Додати» and the cross of a
  /// row do the same.
  List<AppAction> _tableActions(List<DataCode> codes) => [
    AppAction(
      id: 'newCode',
      label: 'Новий код',
      shortcut: AppCommands.create,
      enabled: _write.isAllowed,
      disabledReason: _write.reason,
      run: () async {
        _codeFocus.requestFocus();
        return null;
      },
    ),
    AppAction(
      id: 'removeCode',
      label: 'Вилучити',
      shortcut: AppCommands.markDeletion,
      enabled: _write.isAllowed && codes.isNotEmpty,
      disabledReason: _write.reason ?? 'Кодів немає',
      run: () async {
        _remove(_selected.clamp(0, codes.length - 1));
        return null;
      },
    ),
  ];

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(vatDataTableProvider(widget.org));
    final loaded = value.value;
    if (loaded != null && _codes == null) {
      _codes = [...loaded.codes];
      _updatedAt = loaded.updatedAt;
    }
    final codes = _codes;
    if (codes == null) {
      return AsyncView<VatDataTable>(
        value: value,
        onRetry: () => ref.invalidate(vatDataTableProvider(widget.org)),
        data: (_) => const SizedBox.shrink(),
      );
    }
    final scheme = Theme.of(context).colorScheme;
    // A page that writes typed data: Ctrl+S, and the question
    // before the changes are lost.
    return UnsavedGuard(
      dirty: () => _dirty,
      save: _write.isAllowed
          ? () async {
              await _save();
              return !_dirty;
            }
          : null,
      discard: () {},
      title: 'Закрити таблицю даних?',
      message:
          'Таблицю даних змінено і не записано. Якщо закрити без запису, '
          'зміни буде втрачено.',
      child: ActionHost(
        actions: _actions,
        child: TabOrder.fieldsFirst(
          Builder(
            builder: (context) {
              final busy = ActionHost.of(context).busy;
              return Padding(
                padding: const EdgeInsets.all(12),
                child: vatHeadOverTable(
                  context,
                  head: [
                    Text(
                      'Коди товарів і послуг (УКТЗЕД / ДКПП) та видів діяльності '
                      '(КВЕД), які платник постачає. Якщо коду ПН немає в таблиці, '
                      'ЄРПН зупиняє реєстрацію великої ПН: додайте код, запишіть '
                      'таблицю і подайте пояснення.',
                      style: TextStyle(color: scheme.onSurfaceVariant),
                    ),
                    const SizedBox(height: 12),
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        AppSegmented<DataCodeKind>(
                          segments: [
                            for (final k in DataCodeKind.values)
                              AppSegment(k, k.label, tooltip: k.hint),
                          ],
                          selected: _kind,
                          onChanged: (k) => setState(() {
                            _kind = k;
                            _inputError = null;
                          }),
                        ),
                        SizedBox(
                          width: 220,
                          // Quick entry: Enter adds the code to the table and
                          // keeps the focus in the field.
                          child: EnterSubmits(
                            onSubmit: () {
                              if (_write.isAllowed) _add();
                            },
                            child: FieldEditor(
                              key: ValueKey(_added),
                              meta: FieldMeta(
                                name: 'code',
                                label: 'Код',
                                kind: FieldKind.string,
                                hint: _kind == DataCodeKind.kved
                                    ? 'Напр., 46.90'
                                    : 'Напр., 8703 або 49.41',
                              ),
                              value: _code,
                              focusNode: _codeFocus,
                              readOnly: !_write.isAllowed,
                              errorText: _inputError,
                              onChanged: (v, _, {required commit}) {
                                _code = v?.toString() ?? '';
                                if (_inputError != null) {
                                  setState(() => _inputError = null);
                                }
                              },
                            ),
                          ),
                        ),
                        const ActionButtons(only: ['add']),
                        const SizedBox(width: 16),
                        const ActionButtons(only: ['save']),
                        if (_dirty && loaded != null)
                          TextButton(
                            onPressed: busy ? null : () => _revert(loaded),
                            child: const Text('Скасувати зміни'),
                          ),
                        Text(
                          _dirty
                              ? 'Є незаписані зміни'
                              : _updatedAt == null
                              ? 'Таблицю ще не подавали'
                              : 'Записано ${Fmt.dateTime(_updatedAt)}',
                          key: const Key('data-table-state'),
                          style: TextStyle(
                            color: _dirty
                                ? scheme.primary
                                : scheme.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                    if (_saveError case final e?) ...[
                      const SizedBox(height: 8),
                      ErrorBanner(
                        error: e,
                        onClose: () => setState(() => _saveError = null),
                      ),
                    ],
                    const SizedBox(height: 8),
                    BusyBar(busy: busy),
                  ],
                  table: Card(
                    clipBehavior: Clip.antiAlias,
                    child: ActionHost(
                      actions: _tableActions(codes),
                      // «⋮» of the table: «Новий код» (Ins) and «Вилучити» (Del)
                      // for a finger
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          const Align(
                            alignment: Alignment.centerRight,
                            child: ActionMoreButton(),
                          ),
                          Expanded(
                            child: DenseTable<DataCode>(
                              key: _tableKey,
                              sortPrefsId: 'vat.dataTable',
                              rows: codes,
                              onSelectionChanged: (i, _) => _selected = i,
                              emptyText:
                                  'Таблиця даних порожня. Додайте коди товарів, '
                                  'послуг і видів діяльності.',
                              columns: [
                                GridColumn(
                                  id: 'kindLabel',
                                  role: ColumnRole.code,
                                  label: 'Вид коду',
                                  value: (c) => c.kindLabel,
                                ),
                                GridColumn(
                                  id: 'code',
                                  label: 'Код',
                                  value: (c) => c.code,
                                  flex: 2,
                                ),
                                GridColumn(
                                  id: 'open',
                                  role: ColumnRole.mark,
                                  label: '',
                                  value: (_) => '',
                                  builder: (context, c) => ToolbarIconButton(
                                    key: Key(
                                      'data-table-remove-${c.kind}-${c.code}',
                                    ),
                                    tooltip: AppCommands.withKey(
                                      context,
                                      'Видалити',
                                      AppCommands.markDeletion,
                                    ),
                                    // Del on the row; Tab and Enter pass the
                                    // button by.
                                    inTabOrder: false,
                                    dense: true,
                                    onPressed: busy || !_write.isAllowed
                                        ? null
                                        : () => _remove(codes.indexOf(c)),
                                    icon: Icons.close,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              );
            },
          ),
        ),
      ),
    );
  }
}
