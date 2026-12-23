import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/format/formatters.dart';
import '../../../../core/format/period.dart';
import '../../../../core/json.dart';
import '../../../../core/models/models.dart';
import '../../../../core/period_lock.dart';
import '../../../../core/providers.dart';
import '../../../../core/session.dart';
import '../../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../../core/ui/actions/action_host/action_host.dart';
import '../../../../core/ui/actions/app_action.dart';
import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/async_view/async_view.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/error_view/error_view.dart';
import '../../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../../core/ui/tab_order.dart';
import '../../../../core/validation/validation_errors.dart';
import '../../../print/print_actions.dart';
import '../../settings_api.dart';

/// The report «Наказ про облікову політику» (`accounting_policy {org,
/// date}`): the edition in force on the date by sections and clauses; its
/// default print form is the order itself.
const policyOrderReport = 'accounting_policy';

/// The policy section with the details of its approval (`policy.engine.*`).
const _orderSection = 'engine';

/// The details that belong to a single order. A new edition of the policy is a
/// new order («Про внесення змін…») with its own number, date and ground of the
/// change, so they are not copied from the edition in force. The place of the
/// order is kept.
const _newOrderKeys = ['orderNumber', 'orderDate', 'changeGround'];

/// The accounting policy options, including those of the accounting core
/// (`policyOptions` of the build's model, as `meta.policyOptions` gives them by
/// default). The policy form is built from them.
final policyOptionsProvider =
    FutureProvider.autoDispose<List<PolicyOptionMeta>>(
      (ref) async => (await metaModelOf(ref)).policyOptions,
    );

/// The order on the accounting policy as of a date (the report
/// [policyOrderReport]): its notices tell what the printed order lacks.
final policyOrderProvider = FutureProvider.autoDispose
    .family<ReportResult, ({String org, String date})>(
      (ref, key) => ref.watch(apiProvider).reportRun(policyOrderReport, {
        'org': key.org,
        'date': key.date,
      }),
    );

/// Display text of a catalog item referenced by a policy option (the policy
/// stores only ids).
final _policyRefReprProvider = FutureProvider.autoDispose
    .family<String, ({String type, String id})>((ref, key) async {
      try {
        return (await ref.watch(apiProvider).catalogGet(key.type, key.id))
            .display;
      } on Object {
        return key.id;
      }
    });

/// «Облікова політика»: the organization's effective-dated settings, built from
/// the options the server describes (`meta.policyOptions`). Each has the number
/// of its clause in the accounting policy order, its norm and whether the order
/// prints it. «Друк наказу» (Ctrl+P) prints the saved edition as the order.
/// Every policy key the program reads is an option here: a list of accounts is
/// a field of codes, and a set of named values (the editions of the statement
/// forms) is a field of parts.
class AccountingPolicyCard extends ConsumerStatefulWidget {
  const AccountingPolicyCard({super.key, required this.org, this.focusOption});

  final String org;

  /// The option that gets focus once the card is shown, named
  /// `<module>.<option>`, `<module>.<group>.<option>` or, for a flat option, by
  /// its bare key ([PolicyOptionMeta.isNamedBy]). Enter on a policy clause in
  /// an explanation card opens the policy on that very option, and so does a
  /// link of a closing step. If it is `null` or the card does not show that
  /// option, focus stays where the page puts it.
  final String? focusOption;

  @override
  ConsumerState<AccountingPolicyCard> createState() =>
      _AccountingPolicyCardState();
}

class _AccountingPolicyCardState extends ConsumerState<AccountingPolicyCard> {
  /// Edited values; `null` until the user changes something.
  JsonMap? _draft;

  /// A holder node around the editor of each field (`validFrom`,
  /// [PolicyOptionMeta.id]): the way to the focusable widget inside, for any
  /// kind of editor, as `FormBuilder` does.
  final _holders = <String, FocusNode>{};

  /// [AccountingPolicyCard.focusOption] until the card has shown its
  /// options and the focus went there once.
  late String? _pendingFocus = widget.focusOption;

  FocusNode _holder(String id) =>
      _holders.putIfAbsent(id, () => FocusNode(debugLabel: 'policy-field:$id'));

  @override
  void dispose() {
    for (final n in _holders.values) {
      n.dispose();
    }
    super.dispose();
  }

  /// After a rejected save, focus goes to the field the error names (an empty
  /// required option, `policy.<option>`, `policy.<module>.<option>`,
  /// `validFrom`). A rejection of the whole policy (1002, a closed period)
  /// leaves focus where it was: the field Ctrl+S was pressed in, or the button.
  void _focusAfterRefusal(String? field, FocusNode? before) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final holder = field == null ? null : _holders[field];
      final target =
          holder?.traversalDescendants.firstOrNull ??
          holder?.descendants.where((n) => n.canRequestFocus).firstOrNull;
      if (target != null && holder?.context != null) {
        target.requestFocus();
        Scrollable.ensureVisible(
          holder!.context!,
          alignment: 0.5,
          alignmentPolicy: ScrollPositionAlignmentPolicy.explicit,
        );
        return;
      }
      if (before != null &&
          !before.hasFocus &&
          before.context != null &&
          before.canRequestFocus) {
        before.requestFocus();
      }
    });
  }

  /// The card field that a `policy.set` rejection names: the first message
  /// whose path the card has. `policy.inventoryMethod` is a core option,
  /// `policy.production.maxLevel` a module's,
  /// `policy.closing.doubtfulDebts.method` a group's; a row of a table option
  /// (`….agingBuckets[1].rate`) is the table.
  String? _fieldOf(Object error, List<PolicyOptionMeta> options) {
    for (final e in ValidationErrors.of(error).all) {
      var path = e.fieldPath;
      if (path == null) continue;
      if (path == 'validFrom') return path;
      if (path.startsWith('policy.')) path = path.substring('policy.'.length);
      final bracket = path.indexOf('[');
      if (bracket > 0) path = path.substring(0, bracket);
      for (final o in options) {
        if (o.isNamedBy(path)) return o.id;
      }
    }
    return null;
  }

  String? _validFrom;

  /// The user edited the number, the date or the ground of the order: they
  /// are taken as typed, not cleared for a new edition.
  bool _orderEdited = false;

  /// A failed save: the empty required fields or the messages of the
  /// server (`policy.<field>`), shown above the form until the next save.
  Object? _banner;

  /// What `policy.set` warned about the last save.
  List<ServerNotice> _warnings = const [];

  ({String org, String date}) _key(String date) =>
      (org: widget.org, date: date);

  bool get _dirty => _draft != null || _validFrom != null;

  /// «Діє з» of the edition being edited.
  String _effectiveValidFrom(AccountingPolicy base) =>
      _validFrom ?? _defaultValidFrom(base);

  /// The change makes a new edition: «Діє з» is not the day the edition in
  /// force starts on.
  bool _isNewEdition(AccountingPolicy base) =>
      _effectiveValidFrom(base) != base.validFrom;

  /// The values shown and saved: the saved ones until something changes, then
  /// the draft. In the draft a new edition starts without the order number,
  /// date and ground of the edition in force (a new edition is a new order),
  /// while an edition changed in place keeps them.
  JsonMap _values(AccountingPolicy base) {
    if (!_dirty) return base.values;
    final draft = _draft ?? base.values;
    if (_orderEdited) return draft;
    final section = draft[_orderSection];
    final order = {if (section is Map) ...asJsonMap(section)};
    final saved = base.values[_orderSection];
    final savedOrder = saved is Map
        ? asJsonMap(saved)
        : const <String, Object?>{};
    final fresh = _isNewEdition(base);
    for (final k in _newOrderKeys) {
      if (fresh) {
        order.remove(k);
      } else if (savedOrder.containsKey(k)) {
        order[k] = savedOrder[k];
      }
    }
    if (section is! Map && order.isEmpty) return draft;
    return {...draft, _orderSection: order};
  }

  /// Sets [option] to [value]. A value equal to the shown one changes nothing:
  /// a field that only loses focus (a click on «Наступний місяць») commits its
  /// text again and must not make the card dirty.
  void _change(AccountingPolicy base, PolicyOptionMeta option, Object? value) {
    final values = _values(base);
    if (_sameValue(option.valueIn(values), value)) return;
    setState(() {
      if (option.module == _orderSection &&
          option.group == null &&
          _newOrderKeys.contains(option.field.name)) {
        _orderEdited = true;
      }
      _draft = option.withValue(values, value);
      _warnings = const [];
    });
  }

  static bool _sameValue(Object? a, Object? b) {
    Object? norm(Object? v) => v == '' ? null : v;
    return PolicyValueNote.keyOf(norm(a)) == PolicyValueNote.keyOf(norm(b));
  }

  /// Forgets the edits: another working period shows another edition.
  void _reset() {
    _draft = null;
    _validFrom = null;
    _orderEdited = false;
    _banner = null;
    _warnings = const [];
  }

  /// «Записати політику» from «Діє з».
  Future<String?> _save(
    String date,
    AccountingPolicy base,
    List<PolicyOptionMeta> options,
  ) async {
    final before = FocusManager.instance.primaryFocus;
    final validFrom = _effectiveValidFrom(base);
    final values = _values(base);
    final missing = [
      for (final o in options)
        if (o.field.required &&
            o.field.isVisibleIn(o.sectionOf(values)) &&
            (o.valueIn(values)?.toString() ?? '').isEmpty)
          o,
    ];
    if (missing.isNotEmpty) {
      setState(
        () => _banner = UserError(
          'Заповніть: ${missing.map((o) => o.field.label).join(', ')}',
        ),
      );
      _focusAfterRefusal(missing.first.id, before);
      return null;
    }
    setState(() => _banner = null);
    final AccountingPolicy result;
    try {
      result = await ref
          .read(settingsApiProvider)
          .policySet(widget.org, validFrom, values);
    } on Object catch (e) {
      if (mounted) {
        setState(() => _banner = e);
        _focusAfterRefusal(_fieldOf(e, options), before);
      }
      return null;
    }
    if (!mounted) return null;
    ref
      ..invalidate(policyProvider(_key(date)))
      ..invalidate(policyOrderProvider(_key(date)));
    setState(() {
      _draft = null;
      _validFrom = null;
      _orderEdited = false;
      _warnings = result.warnings;
    });
    final saved = 'Облікову політику збережено з ${Fmt.date(validFrom)}';
    // A new edition after the date of the card (the working period ends on a
    // locked day): the card and its order still show the edition in force on
    // that date.
    if (validFrom.compareTo(date) > 0) {
      return '$saved. На ${Fmt.date(date)} діє попередня редакція: нову '
          'видно й друкується з робочого періоду, що містить '
          '${Fmt.date(validFrom)}';
    }
    return saved;
  }

  /// «Друк наказу»: the saved edition in force on [date].
  Future<String?> _printOrder(String date) async {
    await openPrintForm(
      context,
      ref.read(pdfOpenerProvider),
      ReportPrint(policyOrderReport, {'org': widget.org, 'date': date}),
    );
    return null;
  }

  /// The «Діє з» of a change: the first day of the working period, so a change
  /// made in November is a new edition from November, not the edition in force
  /// rewritten from January over closed months. If the edition in force starts
  /// in the working period or later, its date is used (it is changed in place).
  /// Never a locked day: then the day after the lock date is used.
  String _defaultValidFrom(AccountingPolicy base) => defaultPolicyValidFrom(
    period: ref.read(workingPeriodProvider),
    inForce: base.validFrom,
    lockDate: ref.read(lockDateProvider(widget.org)).value,
  );

  @override
  Widget build(BuildContext context) {
    // The edits belong to the edition of the period they were made in.
    ref.listen(workingPeriodProvider, (prev, next) {
      if (prev != next) setState(_reset);
    });
    final period = ref.watch(workingPeriodProvider);
    final date = period.toIso;
    final value = ref.watch(policyProvider(_key(date)));
    final options = ref.watch(policyOptionsProvider);
    // «Діє з» skips the locked days (_defaultValidFrom)
    ref.watch(lockDateProvider(widget.org));
    final theme = Theme.of(context);
    return TitledCard(
      title: 'Облікова політика на ${Fmt.date(date)}',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            'Зміни діють з указаної дати; попередні періоди рахуються за '
            'політикою, що діяла тоді. Номер біля опції — сталий номер '
            'пункту в наказі про облікову політику.',
            style: theme.textTheme.bodySmall,
          ),
          const SizedBox(height: DsSpace.lg),
          AsyncView<AccountingPolicy>(
            value: value,
            compact: true,
            onRetry: () => ref.invalidate(policyProvider(_key(date))),
            data: (base) => AsyncView<List<PolicyOptionMeta>>(
              value: options,
              compact: true,
              onRetry: () => ref.invalidate(policyOptionsProvider),
              data: (options) {
                final orderValue = ref.watch(policyOrderProvider(_key(date)));
                final order = orderValue.value;
                // A refused order is in sight: not only the missing notices of
                // what it lacks.
                final orderError = orderValue.hasError
                    ? orderValue.error
                    : null;
                // A page that writes typed data: Ctrl+S and the
                // question before the changes are lost.
                return UnsavedGuard(
                  dirty: () => _dirty,
                  save: () async {
                    await _save(date, base, options);
                    return !_dirty;
                  },
                  discard: () => setState(_reset),
                  title: 'Закрити облікову політику?',
                  message:
                      'Облікову політику змінено і не записано. Якщо закрити '
                      'без запису, зміни буде втрачено.',
                  child: ActionHost(
                    actions: _actions(date, base, options, order),
                    child: Builder(
                      builder: (context) => _form(
                        context,
                        date,
                        base,
                        options,
                        order,
                        orderError,
                      ),
                    ),
                  ),
                );
              },
            ),
          ),
        ],
      ),
    );
  }

  List<AppAction> _actions(
    String date,
    AccountingPolicy base,
    List<PolicyOptionMeta> options,
    ReportResult? order,
  ) {
    // An order with no clauses (an entrepreneur keeps no accounting policy, or
    // there is no edition on the date) has nothing to print, and its notice
    // says why.
    final empty = order != null && order.rows.isEmpty;
    return [
      AppAction(
        id: 'save',
        label: 'Записати політику',
        shortcut: AppCommands.save,
        primary: true,
        enabled: _dirty,
        disabledReason: 'Змін немає',
        run: () => _save(date, base, options),
      ),
      AppAction(
        id: 'printOrder',
        label: 'Друк наказу',
        icon: Icons.print_outlined,
        shortcut: AppCommands.print,
        enabled: !_dirty && !empty,
        disabledReason: _dirty
            ? '${AppCommands.withKey(context, 'Спершу запишіть зміни', AppCommands.save)}: '
                  'друкується записана редакція'
            : (order?.notices.firstOrNull?.message ??
                  'Наказу на цю дату немає'),
        run: () => _printOrder(date),
      ),
    ];
  }

  Widget _form(
    BuildContext context,
    String date,
    AccountingPolicy base,
    List<PolicyOptionMeta> options,
    ReportResult? order,
    Object? orderError,
  ) {
    final values = _values(base);
    final busy = ActionHost.of(context).busy;
    final groups = _groupsOf(options);
    final requisites = [
      for (final g in groups)
        if (g.isRequisites) ...g.options,
    ];
    final notes = _OrderNotes(order, base.values);
    final validFrom = _effectiveValidFrom(base);
    final newEdition = _dirty && _isNewEdition(base) && base.validFrom != null;
    if (_pendingFocus case final option?) {
      _pendingFocus = null;
      if (options.where((o) => o.isNamedBy(option)).firstOrNull case final o?) {
        _focusAfterRefusal(o.id, null);
      }
    }
    Widget tile(PolicyOptionMeta o) => _PolicyOptionTile(
      option: o,
      holder: _holder(o.id),
      org: widget.org,
      date: date,
      values: values,
      note: notes.of(o, values),
      onChanged: (v) => _change(base, o, v),
    );
    // Enter and Tab go through the fields («Діє з», the order details, the
    // options) and only then to the buttons, which have their own keys (Ctrl+S,
    // Ctrl+P), as in a data entry form.
    return TabOrder.fieldsFirst(
      Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (_banner case final error?) ...[
            ErrorBanner(
              error: error,
              onClose: () => setState(() => _banner = null),
            ),
            const SizedBox(height: DsSpace.lg),
          ],
          if (_warnings.isNotEmpty) ...[
            ServerNotices(
              key: const Key('policy-saved-warnings'),
              _warnings,
              onClose: () => setState(() => _warnings = const []),
            ),
            const SizedBox(height: DsSpace.lg),
          ],
          if (orderError != null) ...[
            NoticeBanner(
              key: const Key('policy-order-error'),
              tone: StatusTone.error,
              text:
                  'Наказ про облікову політику не сформовано: '
                  '${describeError(orderError)}',
              details: errorDetailsOf(orderError),
              diagnostics: errorDiagnosticsText(orderError),
              actions: [
                TextButton(
                  key: const Key('policy-order-retry'),
                  onPressed: () =>
                      ref.invalidate(policyOrderProvider(_key(date))),
                  child: const Text('Повторити'),
                ),
              ],
            ),
            const SizedBox(height: DsSpace.lg),
          ],
          // Shows what the printed order lacks (no order number, so it is a
          // «ПРОЄКТ»; no ground for a change): the server's notices of the
          // report. An informational one (an entrepreneur has no order) is
          // shown in the «info» tone (ServerNotices).
          if (order?.notices case final notices? when notices.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(bottom: DsSpace.md),
              child: ServerNotices(key: const Key('policy-notices'), notices),
            ),
          Wrap(
            spacing: DsSpace.lg,
            runSpacing: DsSpace.md,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              SizedBox(
                width: 170,
                child: Focus(
                  focusNode: _holder('validFrom'),
                  canRequestFocus: false,
                  skipTraversal: true,
                  child: FieldEditor(
                    key: const ValueKey('policy-validFrom'),
                    meta: const FieldMeta(
                      name: 'validFrom',
                      label: 'Діє з',
                      kind: FieldKind.date,
                      required: true,
                    ),
                    value: validFrom,
                    onChanged: (v, _, {required commit}) {
                      if (v != null) {
                        setState(() {
                          _validFrom = v.toString();
                          _warnings = const [];
                        });
                      }
                    },
                  ),
                ),
              ),
              const ActionButtons(),
              TabOrder.afterFields(
                keyedAction(
                  TextButton(
                    key: const Key('policy-discard'),
                    onPressed: busy || !_dirty ? null : () => setState(_reset),
                    child: const Text('Скасувати зміни'),
                  ),
                ),
              ),
              if (ActionHost.of(context).busyId == 'save')
                // The server recalculates what the options change, which takes
                // minutes on a full database. This line takes the place of the
                // one below, so nothing moves.
                DsLoadingDelay(
                  child: Text(
                    'Перераховуємо облік з ${Fmt.date(validFrom)}: на '
                    'великій базі це триває кілька хвилин',
                    key: const Key('policy-saving'),
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                )
              else if (base.validFrom != null)
                Text(
                  'Чинна редакція з ${Fmt.date(base.validFrom)}',
                  key: const Key('policy-in-force'),
                  style: Theme.of(context).textTheme.bodySmall,
                ),
            ],
          ),
          if (newEdition) ...[
            const SizedBox(height: DsSpace.lg),
            NoticeBanner(
              key: const Key('policy-new-edition'),
              tone: StatusTone.info,
              text:
                  'Нова редакція з ${Fmt.date(validFrom)} затверджується '
                  'новим наказом: вкажіть його номер, дату й підставу зміни, '
                  'інакше наказ друкується з позначкою «ПРОЄКТ». Щоб внести '
                  'реквізити наказу чинної редакції, вкажіть «Діє з» '
                  '${Fmt.date(base.validFrom)}.',
            ),
          ],
          if (requisites.isNotEmpty) ...[
            const SizedBox(height: DsSpace.xl),
            // The name the server gives the group («Реквізити наказу»).
            SectionTitle.minor(requisites.first.moduleLabel),
            const SizedBox(height: DsSpace.md),
            _OptionGrid(
              key: const Key('policy-order'),
              children: [
                for (final o in requisites)
                  if (o.field.isVisibleIn(o.sectionOf(values)))
                    _GridItem(wide: _isWide(o.field), child: tile(o)),
              ],
            ),
          ],
          Column(
            key: const Key('policy-modules'),
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final g in groups)
                if (!g.isRequisites) ...[
                  const SizedBox(height: DsSpace.xl),
                  SectionTitle.minor(g.title),
                  const SizedBox(height: DsSpace.md),
                  // The options of each class under its caption when
                  // the section has more than one class
                  for (final (i, (cls, list)) in g.byClass.indexed) ...[
                    if (g.byClass.length > 1) ...[
                      if (i > 0) const SizedBox(height: DsSpace.lg),
                      Text(
                        cls.title,
                        key: Key('policy-class-${g.module}-${cls.wire}'),
                        style: DsText.caption(context).strong,
                      ),
                      const SizedBox(height: DsSpace.sm),
                    ],
                    _OptionGrid(
                      children: [
                        for (final o in list)
                          if (o.field.isVisibleIn(o.sectionOf(values)))
                            _GridItem(wide: _isWide(o.field), child: tile(o)),
                      ],
                    ),
                  ],
                ],
            ],
          ),
        ],
      ),
    );
  }
}

/// The options of one section of the policy (a module, or the accounting
/// core), in the order of their clauses.
class _OptionGroup {
  _OptionGroup(this.module, this.label, this.options);

  final String module;
  final String label;
  final List<PolicyOptionMeta> options;

  /// Whether the group is the details of the order: none of its options is a
  /// clause.
  bool get isRequisites => options.every((o) => o.clause == null);

  /// The number of the order section the group belongs to, taken from its own
  /// clauses (the payroll section also numbers clauses printed in the
  /// appendix); 0 if none.
  int get sectionNo {
    final own = [
      for (final o in options)
        if (o.clause case final c? when c.section == module) c.sectionNo,
    ];
    final all = [
      for (final o in options)
        if (o.clause case final c?) c.sectionNo,
    ];
    final nos = own.isEmpty ? all : own;
    return nos.isEmpty ? 0 : nos.reduce(math.min);
  }

  /// «1. Основні положення».
  String get title => sectionNo == 0 ? label : '$sectionNo. $label';

  /// The options grouped by class, the classes in the order element, taxpayer
  /// decision, organization setting; each keeps the order of [options]. A class
  /// with no option in the section is left out.
  List<(OptionClass, List<PolicyOptionMeta>)> get byClass => [
    for (final cls in OptionClass.values)
      if (options.where((o) => o.optionClass == cls).toList() case final list
          when list.isNotEmpty)
        (cls, list),
  ];
}

/// The options grouped by section, the groups in the section order of the
/// accounting policy order and the options in clause order.
List<_OptionGroup> _groupsOf(List<PolicyOptionMeta> options) {
  final byModule = <String, List<PolicyOptionMeta>>{};
  for (final o in options) {
    (byModule[o.module] ??= []).add(o);
  }
  final groups = [
    for (final MapEntry(key: module, value: list) in byModule.entries)
      _OptionGroup(module, list.first.moduleLabel, _ordered(list)),
  ];
  // A stable sort: groups without a number keep the order of the server.
  final indexed = groups.indexed.toList()
    ..sort((a, b) {
      final c = a.$2.sectionNo.compareTo(b.$2.sectionNo);
      return c != 0 ? c : a.$1.compareTo(b.$1);
    });
  return [for (final (_, g) in indexed) g];
}

/// The options of one section in order: those without a clause first, then the
/// clauses by number. A group's options without their own clause follow the
/// group's numbered option, in the server's order (12.4 «Резерв сумнівних
/// боргів»: the method, then its period, table and accounts).
List<PolicyOptionMeta> _ordered(List<PolicyOptionMeta> list) {
  final numbered = list.where((o) => o.clause != null).toList()
    ..sort((a, b) => PolicyClauseMeta.compare(a.clause!, b.clause!));
  final anchored = {for (final o in numbered) ?o.group};
  bool follows(PolicyOptionMeta o) =>
      o.clause == null && anchored.contains(o.group);
  final placed = <String>{};
  return [
    ...list.where((o) => o.clause == null && !follows(o)),
    for (final o in numbered) ...[
      o,
      if (o.group case final g? when placed.add(g))
        ...list.where((x) => follows(x) && x.group == g),
    ],
  ];
}

/// What the order adds to a chosen option value: its clause notes from the
/// metadata (`clause.valueNotes`), or else the text the report prints after the
/// saved value («ні — забезпечення на оплату відпусток не створюється; …»),
/// which holds only while the value is the saved one.
class _OrderNotes {
  _OrderNotes(ReportResult? order, this.saved)
    : _printed = _printedNotes(order);

  final JsonMap saved;
  final Map<String, String> _printed;

  static Map<String, String> _printedNotes(ReportResult? order) {
    final out = <String, String>{};
    void visit(ReportRow row) {
      final no = row.cells['no']?.toString() ?? '';
      final value = row.cells['value']?.toString() ?? '';
      final at = value.indexOf(' — ');
      if (no.isNotEmpty && at > 0) out[no] = value.substring(at + 3).trim();
      row.children.forEach(visit);
    }

    order?.rows.forEach(visit);
    return out;
  }

  PolicyValueNote? of(PolicyOptionMeta o, JsonMap values) {
    final clause = o.clause;
    if (clause == null) return null;
    final key = PolicyValueNote.keyOf(o.valueIn(values));
    for (final n in clause.valueNotes) {
      if (n.value == key) return n.note.isEmpty ? null : n;
    }
    if (clause.valueNotes.isNotEmpty) return null;
    final printed = _printed[clause.number];
    if (printed == null || key != PolicyValueNote.keyOf(o.valueIn(saved))) {
      return null;
    }
    return PolicyValueNote(value: key, note: printed);
  }
}

/// Whether the option takes a whole form row: a multi-line text, a value of
/// several parts (the editions of the statement forms, all on one line) or a
/// table ([_isTable]).
bool _isWide(FieldMeta f) =>
    f.kind == FieldKind.text || f.kind == FieldKind.composite;

/// A table option: rows of parts (`kind: COMPOSITE`, `multiple: true`, such as
/// the debt age groups with their doubtfulness rates), with a JSON array of
/// part objects as its value.
bool _isTable(FieldMeta f) => f.kind == FieldKind.composite && f.multiple;

/// A cell of [_OptionGrid]; a [wide] one takes the whole row (a multi-line
/// text).
class _GridItem {
  const _GridItem({required this.child, this.wide = false});

  final Widget child;
  final bool wide;
}

/// The options in as many equal columns as the card width holds: the form fills
/// the window at any size and reflows when the size changes.
class _OptionGrid extends StatelessWidget {
  const _OptionGrid({super.key, required this.children});

  final List<_GridItem> children;

  /// The narrowest column: a label of an option on one or two lines.
  static const double minColumn = 340;
  static const double gap = DsSpace.xl;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final width = box.maxWidth;
      final columns = math.max(1, ((width + gap) / (minColumn + gap)).floor());
      final cell = (width - gap * (columns - 1)) / columns;
      return Wrap(
        spacing: gap,
        runSpacing: DsSpace.lg,
        children: [
          for (final item in children)
            SizedBox(width: item.wide ? width : cell, child: item.child),
        ],
      );
    },
  );
}

/// One option: its editor and, below it, the number of its clause in the order,
/// the norm it comes from (a norm not checked against the primary source is
/// marked with a status), «у наказ не входить» for a clause the order does not
/// print, and what the order adds to the chosen value.
class _PolicyOptionTile extends ConsumerWidget {
  const _PolicyOptionTile({
    required this.option,
    required this.holder,
    required this.org,
    required this.date,
    required this.values,
    required this.note,
    required this.onChanged,
  });

  final PolicyOptionMeta option;

  /// The holder of the editor (`_AccountingPolicyCardState._holders`).
  final FocusNode holder;
  final String org;

  /// Date the policy is shown for (the working period's end); the server
  /// evaluates date-dependent choice conditions on it.
  final String date;
  final JsonMap values;
  final PolicyValueNote? note;
  final ValueChanged<Object?> onChanged;

  String get _id => option.id;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final f = option.field;
    final value = option.valueIn(values);
    final id = value?.toString();
    final type = f.refType;
    String? repr;
    if (f.kind == FieldKind.ref &&
        type != null &&
        id != null &&
        id.isNotEmpty) {
      repr = ref.watch(_policyRefReprProvider((type: type, id: id))).value;
    }
    final clause = option.clause;
    final note = this.note;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Focus(
          focusNode: holder,
          canRequestFocus: false,
          skipTraversal: true,
          child: _isTable(f)
              ? _PolicyTable(
                  key: ValueKey('policy-$_id'),
                  id: _id,
                  meta: f,
                  value: value,
                  onChanged: onChanged,
                )
              : FieldEditor(
                  key: ValueKey('policy-$_id'),
                  meta: f,
                  value: value,
                  repr: repr,
                  org: org,
                  choice: () => (
                    form: ChoiceForm.policy(option.formKey),
                    field: f.name,
                    table: null,
                    org: org,
                    date: date,
                    values: option.sectionOf(values),
                    row: null,
                  ),
                  onChanged: (v, _, {required commit}) => onChanged(v),
                ),
        ),
        if (clause != null) ...[
          const SizedBox(height: DsSpace.xs),
          _ClauseLine(id: 'policy-clause.$_id', clause: clause),
        ],
        if (note != null) ...[
          const SizedBox(height: DsSpace.xs),
          _ValueNote(
            id: 'policy-note.$_id',
            note: note,
            printed: clause?.printed ?? true,
          ),
        ],
      ],
    );
  }
}

/// A table option ([_isTable]) edited in place: a row per object of the value,
/// with the parts as its fields (a number of days, a rate) and «Додати рядок
/// (Ins)» under the rows. The keyboard works as in a table part
/// ([DsFieldRows]): Enter goes through the cells and on to the next row, Ins
/// adds a row, Del deletes the row after a question. The value is the array of
/// the rows with a part filled in: a newly added row still empty stays on the
/// screen but not in the value.
class _PolicyTable extends StatefulWidget {
  const _PolicyTable({
    super.key,
    required this.id,
    required this.meta,
    required this.value,
    required this.onChanged,
  });

  /// [PolicyOptionMeta.id]: the name of the rows in the semantics tree.
  final String id;
  final FieldMeta meta;
  final Object? value;
  final ValueChanged<Object?> onChanged;

  @override
  State<_PolicyTable> createState() => _PolicyTableState();
}

class _PolicyTableState extends State<_PolicyTable> {
  /// The rows on the screen, each with its uid (`#`).
  late List<JsonMap> _rows = _rowsOf(widget.value);

  /// The value this table last gave. A different one comes from outside
  /// («Скасувати зміни», another edition) and replaces the rows.
  Object? _given;
  var _uid = 0;

  List<JsonMap> _rowsOf(Object? value) => [
    for (final r in value is List ? value : const <Object?>[])
      if (r is Map) {...asJsonMap(r), '#': ++_uid},
  ];

  @override
  void didUpdateWidget(_PolicyTable old) {
    super.didUpdateWidget(old);
    if (jsonEncode(widget.value) != jsonEncode(_given ?? old.value)) {
      _rows = _rowsOf(widget.value);
      _given = null;
    }
  }

  void _emit() {
    final value = [
      for (final r in _rows)
        if (widget.meta.parts.any((p) => r[p.name] != null))
          {for (final p in widget.meta.parts) p.name: ?r[p.name]},
    ];
    _given = value;
    widget.onChanged(value);
  }

  /// A number of a part as JSON has it: an integer, a fraction (`0.2`).
  static Object? _wire(FieldMeta part, Object? v) {
    if (v is! String || !part.kind.isNumeric) return v;
    return num.tryParse(v) ?? v;
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    mainAxisSize: MainAxisSize.min,
    children: [
      Text(widget.meta.label, style: DsText.caption(context).strong),
      const SizedBox(height: DsSpace.sm),
      if (_rows.isEmpty)
        Padding(
          padding: const EdgeInsets.only(bottom: DsSpace.sm),
          child: Text(
            AppCommands.byInput(
              context,
              keys:
                  'Рядків немає. Натисніть ${AppCommands.createKey}, щоб додати рядок.',
              touch: 'Рядків немає. Додайте рядок кнопкою нижче.',
            ),
            style: DsText.captionMuted(context),
          ),
        ),
      DsFieldRows(
        name: widget.id,
        rowCount: _rows.length,
        rowKey: (i) => _rows[i]['#']!,
        expandCells: true,
        cells: (_, i) => [
          for (final part in widget.meta.parts)
            Expanded(
              child: FieldEditor(
                meta: part,
                value: _rows[i][part.name],
                onChanged: (v, _, {required commit}) {
                  final value = _wire(part, v);
                  if (jsonEncode(value) == jsonEncode(_rows[i][part.name])) {
                    return;
                  }
                  setState(() {
                    if (value == null || value == '') {
                      _rows[i].remove(part.name);
                    } else {
                      _rows[i][part.name] = value;
                    }
                  });
                  _emit();
                },
              ),
            ),
        ],
        onAdd: () => setState(() => _rows.add({'#': ++_uid})),
        onRemove: (i) {
          setState(() => _rows.removeAt(i));
          _emit();
        },
        addKey: Key('policy-add-${widget.id}'),
      ),
    ],
  );
}

/// «п. 1.1 · НП(С)БО 9 «Запаси» п. 16, редакція від 01.01.2023», with the
/// statuses «не звірено» and «у наказ не входить».
class _ClauseLine extends StatelessWidget {
  const _ClauseLine({required this.id, required this.clause});

  final String id;
  final PolicyClauseMeta clause;

  @override
  Widget build(BuildContext context) {
    final muted = DsText.captionMuted(context);
    final norm = clause.norm;
    final edition = norm == null ? '' : NormFormat.redaction(norm);
    return withSemanticsId(
      'status:$id',
      Wrap(
        spacing: DsSpace.md,
        runSpacing: DsSpace.xxs,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          Text(
            'п. ${clause.number}',
            style: DsText.caption(context).strong.tabular,
          ),
          if (norm != null)
            Text(
              edition.isEmpty
                  ? NormFormat.norm(norm)
                  : '${NormFormat.norm(norm)}, $edition',
              style: muted,
            ),
          if (norm != null && norm.verified == false)
            const _Status(
              tone: StatusTone.warning,
              label: 'не звірено',
              tooltip:
                  'Норму ще не звірено з першоджерелом: у наказі вона не '
                  'друкується',
            ),
          if (!clause.printed)
            const _Status(
              tone: StatusTone.neutral,
              label: 'у наказ не входить',
              tooltip:
                  'Номер пункту сталий, але наказ цього пункту не друкує: '
                  'це не елемент облікової політики',
            ),
        ],
      ),
    );
  }
}

/// A clause status with its explanation on mouse hover. The clause node says
/// its number first («п. 1.2\nу наказ не входить»), not the tooltip of the
/// status before it, which the browser would put before the label.
class _Status extends StatelessWidget {
  const _Status({
    required this.tone,
    required this.label,
    required this.tooltip,
  });

  final StatusTone tone;
  final String label;
  final String tooltip;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: tooltip,
    excludeFromSemantics: true,
    child: StatusPill(tone: tone, label: label),
  );
}

/// What the order says about the chosen value; a warning when the choice
/// needs attention. A clause the order does not print has no «У наказі:».
class _ValueNote extends StatelessWidget {
  const _ValueNote({
    required this.id,
    required this.note,
    required this.printed,
  });

  final String id;
  final PolicyValueNote note;

  /// The order prints the clause.
  final bool printed;

  @override
  Widget build(BuildContext context) {
    final tone = note.warning ? StatusTone.warning : StatusTone.info;
    final color = Theme.of(context).colorScheme.toneColor(tone);
    return withSemanticsId(
      'status:$id',
      Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(noticeIconOf(tone), size: DsSize.iconSm, color: color),
          const SizedBox(width: DsSpace.xs),
          Expanded(
            child: Text(
              printed ? 'У наказі: ${note.note}' : _capitalized(note.note),
              style: DsText.caption(context),
            ),
          ),
        ],
      ),
    );
  }
}

String _capitalized(String s) =>
    s.isEmpty ? s : '${s[0].toUpperCase()}${s.substring(1)}';

/// The default «Діє з» of an accounting policy change made in the working
/// [period]: its first day, or that of the edition [inForce] when that edition
/// starts in the period or later; if that day is locked, the day after
/// [lockDate].
String defaultPolicyValidFrom({
  required Period period,
  String? inForce,
  String? lockDate,
}) {
  var date = inForce != null && inForce.compareTo(period.fromIso) >= 0
      ? inForce
      : period.fromIso;
  if (isDateLocked(date, lockDate)) {
    final lock = Fmt.parseIso(lockDate)!;
    date = Fmt.iso(DateTime(lock.year, lock.month, lock.day + 1));
  }
  return date;
}
