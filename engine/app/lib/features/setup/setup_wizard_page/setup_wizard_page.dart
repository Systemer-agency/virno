import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/format/decimal.dart';
import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/format/requisites.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/models/org_profile.dart';
import '../../../core/rpc/rpc_client.dart';
import '../../../core/providers.dart';
import '../../../core/session.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_target/action_target.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/first_focus.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/ui/form_grid/form_grid.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/pickers/pickers.dart';
import '../../../core/validation/iban.dart';
import '../../../core/validation/validation_errors.dart';
import '../../../shell/routes.dart';
import '../../bases/base_session.dart';
import '../../catalogs/catalog_item_page/catalog_tables.dart';
import '../../settings/settings_page/accounting_policy_card/accounting_policy_card.dart'
    show policyOptionsProvider;
import '../setup_api.dart';
import '../setup_fields.dart';
import '../setup_logic.dart';
import '../setup_slots.dart';
import '../setup_start.dart';
import '../setup_tax_options.dart';

part 'balances_step.dart';
part 'chart_step.dart';
part 'kind_step.dart';
part 'policy_step.dart';
part 'requisites_step.dart';
part 'start_step.dart';
part 'summary_step.dart';
part 'tax_step.dart';
part 'wizard_fields.dart';
part 'wizard_part_context.dart';
part 'wizard_rows.dart';

/// The «Нове підприємство» wizard, like «Помічник» in BAS: steps with «Назад» /
/// «Далі». The draft is saved on the server after each step, [autosaveDelay]
/// after the last edit and when the wizard is left (another page, F1), so what
/// is typed on a step survives leaving and returning. The last step calls one
/// atomic `org.create`.
class SetupWizardPage extends ConsumerStatefulWidget {
  const SetupWizardPage({super.key});

  /// An edit is saved in the draft this long after the last one.
  static const autosaveDelay = Duration(milliseconds: 700);

  /// «Залишки» and «Підсумок» ask `setup.preview` this long after the last
  /// edit ([_SetupWizardPageState._askPreview]).
  static const previewDelay = Duration(milliseconds: 400);

  /// A `setup.preview` with no response for this long counts as a failure that
  /// the wizard reports, not an endless wait.
  static const previewTimeout = Duration(seconds: 30);

  @override
  ConsumerState<SetupWizardPage> createState() => _SetupWizardPageState();
}

class _SetupWizardPageState extends ConsumerState<SetupWizardPage> {
  /// The least height of the «Реквізити» tables: a header and a few rows of the
  /// grid with its tabs.
  static const _tablesMinHeight = 260.0;

  /// The same on a phone held sideways: the tabs, a header and two rows.
  static const _tablesLeastHeight = 166.0;

  SetupDraft? _draft;
  Object? _loadError;
  int _index = 0;
  bool _restored = false;
  StepCheck? _check;
  List<String> _serverErrors = const [];

  /// Messages of the last failed `org.create` under the fields that own
  /// them ([setupFieldOfPath]): `requisites.code`, `bankAccounts[1].iban`,
  /// `balances.cash.<uid>.account`. A field loses its message once edited.
  Map<String, String> _fieldErrors = const {};
  final _tablesKey = GlobalKey<CatalogTablesPanelState>();
  int _bankUid = 0;
  int _uid = 0;

  /// Short name last derived from the full name: replaced while the user
  /// has not edited it.
  String? _autoShort;

  /// The composition of the statements last proposed by the category:
  /// replaced while the user has not chosen another one.
  String? _autoFramework;

  /// The draft's API, kept for [dispose] (there is no `ref` there).
  late final SetupApi _api;

  /// The timer that saves unsaved edits; if the wizard is left before it fires,
  /// [dispose] saves them.
  Timer? _autosave;
  bool _dirty = false;

  /// The fields and buttons of the step (not the list of steps).
  final _panelFocus = FocusNode(
    debugLabel: 'setup-panel',
    canRequestFocus: false,
    skipTraversal: true,
  );

  /// The rows of each tab of «Залишки»: Ins anywhere on the step adds a
  /// row to the open tab ([_addBalanceRow]).
  final _rowsKeys = <BalanceTab, GlobalKey<DsFieldRowsState>>{};

  /// The tabs of «Залишки» while the step is shown.
  TabController? _balanceTabsController;

  /// The step fields: the first of them gets the focus when a step opens.
  final _stepFocus = FocusNode(
    debugLabel: 'setup-step',
    canRequestFocus: false,
    skipTraversal: true,
  );

  /// «Далі» / «Створити»: the focus of a step without fields («Підсумок»).
  final _primaryFocus = FocusNode(
    debugLabel: 'setup-primary',
    canRequestFocus: false,
    skipTraversal: true,
  );

  /// The `setup.preview` response for the draft [_previewOf]: from it
  /// «Підсумок», the check of 00 on «Залишки» and the values under the rows
  /// show the entries, the balance and the hryvnias the server would post; the
  /// client computes none of them. `null` if not asked yet or rejected
  /// ([_previewRefusal]).
  SetupResult? _preview;

  /// The refusal of the last `setup.preview`: an error of a field of the
  /// draft, as `org.create` would refuse it.
  RpcException? _previewRefusal;

  /// The failure of the last `setup.preview` that is not a refusal of a
  /// field (no answer in [SetupWizardPage.previewTimeout], the connection):
  /// its words.
  String? _previewFailure;

  /// The draft the preview answered ([_draftKey]).
  String? _previewOf;

  /// What the last preview response said about the check of 00 for the kind of
  /// draft it answered ([SetupResult.balanceClosedTo]). It is kept through a
  /// rejection or a failure, so the check does not come and go; `null` if there
  /// is no response yet.
  ({OrgKind kind, String? closedTo})? _balanceRule;
  Timer? _previewTimer;
  int _previewSeq = 0;

  /// The draft and the params `setup.profileDefault.get` was asked for
  /// ([_askDefaults]).
  String? _defaultsAsked;

  /// Whether the profile flags are still to be filled by the kind: a new draft
  /// has none (the client keeps no typical flag) and a new kind («Вид
  /// суб'єкта») clears them; the kind's typical ones
  /// (`setup.profileDefault.get`) fill the blank ones when they arrive. A saved
  /// draft keeps its own.
  bool _profileOfNewKind = true;

  /// Asks the server, once for the draft's current profile, for the typical
  /// values of a new organization ([SetupDraft.defaults],
  /// `setup.profileDefault.get`). The answers that the draft lacks take them:
  /// the profile flags after a new kind cleared them ([_profileOfNewKind]) and
  /// the period of the profit tax. The flags that switch nothing on for the
  /// profile are switched off. The policy options take theirs on the step
  /// «Облікова політика».
  void _askDefaults() {
    final params = setupDefaultsParams(d);
    final asked = '${identityHashCode(d)}:${jsonEncode(params)}';
    if (_defaultsAsked == asked) return;
    _defaultsAsked = asked;
    final draft = d;
    unawaited(() async {
      final SetupDefaults defaults;
      try {
        defaults = await _api.setupDefaults(params);
      } on RpcException {
        // If they are unknown, `org.create` takes the same typical values
        // itself.
        return;
      }
      if (!mounted || !identical(draft, _draft)) return;
      d.defaults = defaults;
      var changed = false;
      if (_profileOfNewKind && defaults.request.contains('"${d.kind.wire}"')) {
        _profileOfNewKind = false;
        for (final MapEntry(:key, :value) in defaults.profile.entries) {
          if (d.get('profile.$key') == null) {
            d.set('profile.$key', value);
            changed = true;
          }
        }
      }
      if (defaults.policyValue('closing.profitTaxPeriod') case final String v
          when d.str('tax.profitTaxPeriod').isEmpty) {
        d.set('tax.profitTaxPeriod', v);
        changed = true;
      }
      // A flag that switches nothing on for the profile is not asked and must
      // not stay «так» ([SetupDraft.fitProfileFlags]).
      if (d.fitProfileFlags()) changed = true;
      if (changed) {
        _changed(null, false);
      } else {
        _rebuild(() {});
      }
    }());
  }

  /// The accounts of «Капітал і інше» and «Податки» once fetched
  /// ([_askBalanceTables]); a draft loaded later gets them immediately.
  SetupBalanceTables? _balanceTables;
  bool _balanceTablesAsked = false;

  /// Asks the server once for the accounts of the «Капітал і інше» and
  /// «Податки» tables of «Залишки» (`setup.balanceTables.get`,
  /// [SetupDraft.balanceTables]): the client names no account.
  void _askBalanceTables() {
    d.balanceTables ??= _balanceTables;
    if (_balanceTablesAsked) return;
    _balanceTablesAsked = true;
    unawaited(() async {
      final SetupBalanceTables tables;
      try {
        tables = await _api.balanceTables();
      } on RpcException {
        // If they are unknown, the request asks for them again
        // ([SetupApi.create]).
        return;
      }
      if (!mounted) return;
      _balanceTables = tables;
      _rebuild(() => d.balanceTables = tables);
    }());
  }

  /// The draft, the kind, the date and the state registration date that the tax
  /// options were asked for ([_askTaxOptions]).
  String? _taxOptionsAsked;

  /// Asks the server, once per kind, accounting start and state registration
  /// date of the draft, for the tax systems and rates ([SetupDraft.taxOptions],
  /// `setup.taxOption.list`); the draft then keeps a system and a rate that the
  /// server offers ([SetupDraft.normalize]).
  void _askTaxOptions() {
    final kind = d.kind;
    final date = d.str('start.date');
    final registration = d.registrationDate;
    final asked = '${identityHashCode(d)}:$kind:$date:$registration';
    if (_taxOptionsAsked == asked) return;
    _taxOptionsAsked = asked;
    final draft = d;
    unawaited(() async {
      final SetupTaxOptions options;
      try {
        options = await _api.taxOptions(
          kind,
          date.isEmpty ? null : date,
          registrationDate: registration,
        );
      } on RpcException {
        // If they are unknown, `org.create` checks the profile by the same
        // rules.
        return;
      }
      if (!mounted ||
          !identical(draft, _draft) ||
          d.kind != kind ||
          d.registrationDate != registration) {
        return;
      }
      d.taxOptions = options;
      // Only the tax answers follow the options: the rest of the draft is the
      // accountant's ([SetupDraft.fitTaxOptions]).
      if (d.fitTaxOptions()) {
        // The VAT status follows the system and the rate (the parts).
        for (final p in d.parts.all) {
          p.normalize?.call(d);
        }
        _changed(null, false);
      } else {
        _rebuild(() {});
      }
    }());
  }

  /// The items of the code catalogs used in the rows of «Залишки» (`currency`,
  /// `country`), by their codes in upper case (`_askCodes`).
  final _codeItems = <String, Map<String, CatalogItem>>{};

  /// The catalogs of [_codeItems] already requested.
  final _codesAsked = <String>{};

  @override
  void initState() {
    super.initState();
    _api = ref.read(setupApiProvider);
    unawaited(_load());
  }

  @override
  void dispose() {
    _autosave?.cancel();
    _previewTimer?.cancel();
    // Left with unsaved edits (F1, another section): they are saved to the
    // draft now, as the wizard promises «Чернетка зберігається».
    if (_dirty && _draft != null) {
      d.set('step', '$_index');
      unawaited(_api.saveDraft(d).catchError((Object _) {}));
    }
    _panelFocus.dispose();
    _stepFocus.dispose();
    _primaryFocus.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final saved = await _api.loadDraft();
      if (!mounted) return;
      final company = ref.read(setupStartProvider.notifier).take();
      setState(() {
        _draft = saved ?? _newDraft(company);
        _restored = saved != null;
        // A new draft takes the server's profile flags; a saved one keeps its
        // own.
        _profileOfNewKind = saved == null;
        final steps = setupStepsOf(_draft!);
        _index = (int.tryParse(_draft!.str('step')) ?? 0).clamp(
          0,
          steps.length - 1,
        );
        for (final r in bankRows(_draft!)) {
          final id = int.tryParse('${r['uid']}'.replaceAll('b', '')) ?? 0;
          if (id > _bankUid) _bankUid = id;
        }
        for (final tab in allBalanceTabs(_draft!)) {
          for (final r in _draft!.rows('balances.${tab.name}')) {
            final id = int.tryParse('${r['uid']}') ?? 0;
            if (id > _uid) _uid = id;
          }
        }
      });
      _focusStep();
      // A draft restored on «Залишки» or «Підсумок» shows the server's preview.
      _askPreview(now: true);
      // A draft saved with the names of the chosen КВЕД only.
      unawaited(_resolveActivityCodes());
    } on Object catch (e) {
      if (mounted) setState(() => _loadError = e);
    }
  }

  /// A new draft; given [company] (the name typed when its database was
  /// created), its names and its type are already filled in ([companyOfName]).
  SetupDraft _newDraft(String? company) {
    final draft = SetupDraft(_api.parts);
    if (company == null) return draft;
    final start = companyOfName(company);
    draft
      ..set('requisites.fullName', start.fullName)
      ..set('requisites.shortName', start.shortName);
    if (start.legalForm case final form?) draft.set('legalForm', form);
    // The short name follows the full one until someone types their own.
    if (shortNameOf(start.fullName) == start.shortName) {
      _autoShort = start.shortName;
    }
    return draft;
  }

  SetupDraft get d => _draft!;
  List<SetupStep> get _steps => setupStepsOf(d);
  SetupStep get _step => _steps[_index.clamp(0, _steps.length - 1)];

  /// A change that is not an answer of the accountant (the VAT rate the
  /// server gave): the step is drawn again, the draft is not saved.
  void _rebuild(VoidCallback change) => setState(change);

  /// Runs after an answer of the draft changes: the dependent answers follow
  /// ([SetupDraft.normalize]) and the draft is saved. With [normalize] `false`
  /// they do not follow: that is for the server's typical values and options,
  /// which change nothing else in the draft.
  void _changed([String? field, bool normalize = true]) {
    setState(() {
      if (normalize) d.normalize();
      _check = null;
      if (field != null && _fieldErrors.containsKey(field)) {
        _fieldErrors = {..._fieldErrors}..remove(field);
      }
    });
    _dirty = true;
    _autosave?.cancel();
    _autosave = Timer(SetupWizardPage.autosaveDelay, () => unawaited(_save()));
    _askPreview();
  }

  /// The steps that show `setup.preview`: «Залишки» and «Підсумок».
  bool get _showsPreview =>
      _step == SetupStep.balances || _step == SetupStep.summary;

  /// Asks `setup.preview` for the current draft, [SetupWizardPage.previewDelay]
  /// after the last edit (at once with [now]); does nothing if the step shows
  /// no preview or the response is already for this draft.
  void _askPreview({bool now = false}) {
    if (_draft == null || !_showsPreview) return;
    if (_previewFresh) return;
    _previewTimer?.cancel();
    _previewTimer = Timer(
      now ? Duration.zero : SetupWizardPage.previewDelay,
      () => unawaited(_runPreview()),
    );
  }

  /// The draft as the preview sees it: what `org.create` would take (the step
  /// the wizard is on is not part of it).
  String _draftKey() => jsonEncode(d.toJson()..remove('step'));

  /// Whether the preview response is for the current draft, so its numbers may
  /// be shown. Otherwise the step says «рахується…» and never shows the numbers
  /// of an older draft as current.
  bool get _previewFresh => _previewOf != null && _previewOf == _draftKey();

  /// Runs `setup.preview` on the current draft now. The response (the
  /// rejection, the failure) is kept if it is the last call made or it is for
  /// the current draft; `null` if rejected or failed.
  Future<SetupResult?> _runPreview() async {
    _previewTimer?.cancel();
    final of = _draftKey();
    final seq = ++_previewSeq;
    SetupResult? result;
    RpcException? refusal;
    String? failure;
    try {
      final policyOptions = await ref.read(policyOptionsProvider.future);
      result = await _api
          .preview(d, policyOptions: policyOptions)
          .timeout(SetupWizardPage.previewTimeout);
    } on RpcException catch (e) {
      if (e.isValidation) {
        refusal = e;
      } else {
        failure = 'Сервер не порахував перегляд: ${e.message}';
      }
    } on TimeoutException {
      failure =
          'Сервер не відповів за '
          '${SetupWizardPage.previewTimeout.inSeconds} с — перегляд не '
          'пораховано';
    }
    if (!mounted) return result;
    if (seq == _previewSeq || of == _draftKey()) {
      _rebuild(() {
        if (result != null) {
          _balanceRule = (kind: d.kind, closedTo: result.balanceClosedTo);
        }
        _preview = result;
        _previewRefusal = refusal;
        _previewFailure = failure;
        _previewOf = of;
      });
    }
    return result;
  }

  /// The server's rejection under the step, without the lines the step already
  /// shows: «Залишки» (the band of 00) and «Підсумок» list the rejection of
  /// `setup.preview` themselves, so «Далі» rejected by the same preview would
  /// show each line twice.
  List<String> get _serverErrorsToShow {
    final shown = switch (_step) {
      SetupStep.balances ||
      SetupStep.summary => {for (final l in _previewErrorLines) l.text},
      _ => const <String>{},
    };
    return [
      for (final e in _serverErrors)
        if (!shown.contains(e)) e,
    ];
  }

  /// The lines of the rejection or failure of the preview of the draft as it is
  /// now, with the step and the row each field error belongs to
  /// ([setupErrorEntries]).
  List<SetupErrorLine> get _previewErrorLines {
    if (!_previewFresh) return const [];
    return [
      if (_previewFailure case final failure?) (text: failure, path: null),
      if (_previewRefusal case final e?)
        ...setupErrorEntries(e.message, [
          for (final m in ValidationErrors.of(e).all)
            (field: m.fieldPath, message: m.message),
        ], d),
    ];
  }

  /// The preview response for the current draft; `null` while it is being
  /// computed, or if it was rejected or failed.
  SetupResult? get _freshPreview => _previewFresh ? _preview : null;

  /// Looks up the codes of the kinds of activity chosen in the table: a choice
  /// in a reference field gives the id and name («Виробництво інших меблів»),
  /// not the class code by which the «Є виробництво» profile is decided (a main
  /// КВЕД of section C, [SetupDraft.normalize]); without the code, 31.09 would
  /// not turn it on. The code is asked of the classifier, and the row shows
  /// «31.09 Виробництво інших меблів», as the server presents a `kved` item
  /// («{code} {name}»).
  Future<void> _resolveActivityCodes() async {
    final ids = <String>{
      for (final r in activityRows(d))
        if (!isKvedClassCode(activityCode(r)) &&
            (r['kved']?.toString().trim() ?? '').isNotEmpty)
          r['kved'].toString().trim(),
    };
    if (ids.isEmpty) return;
    final api = ref.read(apiProvider);
    final shown = <String, String>{};
    for (final id in ids) {
      try {
        final item = await api.catalogGet('kved', id);
        if (isKvedClassCode(item.code)) {
          shown[id] = '${item.code} ${item.name}'.trim();
        }
      } on Object {
        // The profile stays as the accountant sets it on the step «Облікова
        // політика».
      }
    }
    if (!mounted || shown.isEmpty) return;
    final rows = [
      for (final r in activityRows(d))
        {...r, 'kved\$': ?shown[r['kved']?.toString().trim()] ?? r['kved\$']},
    ];
    d.setRows('requisites.$activitiesTable', rows);
    _changed();
  }

  /// The IBANs whose bank has already been asked ([_resolveBankNames]).
  final _askedIbans = <String>{};

  /// Fills in the bank of each «Банківські рахунки» row with an IBAN and no
  /// bank typed: the name that the bank account card takes on save, by the МФО
  /// of the IBAN, shown in the table at once.
  Future<void> _resolveBankNames() async {
    final ibans = <String>{
      for (final r in bankRows(d))
        if ((r['bankName']?.toString().trim() ?? '').isEmpty) ?_ibanOf(r),
    }.difference(_askedIbans);
    if (ibans.isEmpty) return;
    _askedIbans.addAll(ibans);
    final banks = <String, String>{};
    for (final iban in ibans) {
      if (await _api.bankOfIban(iban) case final bank?) banks[iban] = bank;
    }
    if (!mounted || banks.isEmpty) return;
    d.setRows('requisites.$bankAccountsTable', [
      for (final r in bankRows(d))
        if ((r['bankName']?.toString().trim() ?? '').isEmpty &&
            banks[_ibanOf(r)] != null)
          {...r, 'bankName': banks[_ibanOf(r)]}
        else
          r,
    ]);
    _changed();
  }

  static String? _ibanOf(JsonMap row) {
    final iban = row['iban']?.toString().replaceAll(RegExp(r'\s'), '') ?? '';
    return iban.length == 29 ? iban.toUpperCase() : null;
  }

  Future<void> _save() async {
    _autosave?.cancel();
    _dirty = false;
    d.set('step', '$_index');
    try {
      await _api.saveDraft(d);
    } on Object catch (e) {
      if (mounted) showErrorSnack(context, e);
    }
  }

  Future<void> _goTo(int index) async {
    if (index == _index) return;
    if (index > _index) {
      // Forward only through valid steps.
      for (var i = _index; i < index; i++) {
        final c = checkStep(_steps[i], d);
        if (!c.ok) {
          setState(() {
            _index = i;
            _check = c;
          });
          return;
        }
      }
    }
    setState(() {
      _index = index;
      _check = null;
      _serverErrors = const [];
      _fieldErrors = const {};
    });
    _focusStep();
    _askPreview(now: true);
    await _save();
  }

  /// The metadata label of the type of a created object: «Податковий статус»
  /// for a ФОП and a legal entity alike, as the server names it.
  String? _typeLabel(SetupCreated c) {
    if (c.kind == 'document') {
      return (ref.read(documentTypesProvider).value ?? const [])
          .where((t) => t.code == c.type)
          .firstOrNull
          ?.label;
    }
    return (ref.read(catalogTypesProvider).value ?? const [])
        .where((t) => t.code == c.type)
        .firstOrNull
        ?.label;
  }

  /// Ins on «Залишки» (on the tab bar, a note or «Далі», as well as in the
  /// rows, which handle it themselves) adds a row to the open tab, as the hint
  /// «Додати рядок (Ins)» says.
  void _addBalanceRow() {
    final tabs = _balanceTabs;
    final at = _balanceTabsController?.index ?? 0;
    if (at < 0 || at >= tabs.length) return;
    _rowsKeys[tabs[at]]?.currentState?.add();
  }

  /// After the frame that builds the step, its first field gets focus: the
  /// chosen kind of «Вид суб'єкта», the month of «Дата початку обліку», the tab
  /// strip of «Залишки» (Ins adds a row to the open tab at once, ← / → switch
  /// the tabs, Tab goes into the tab). This happens when the wizard opens and
  /// after every move to another step: a click on a step, «Далі» or «Назад»
  /// pressed with the mouse, Enter or Space, Ctrl+Enter in a field or on a
  /// button (otherwise the first Tab would go to the header of the shell, and
  /// Ctrl+Enter on «Далі» would leave focus on a page node, 18 Tabs from the
  /// first field).
  ///
  /// A step without fields («Підсумок») starts on its main button «Створити»:
  /// Enter and Ctrl+Enter create, and the first Tab goes to «Назад», not to
  /// «Почати спочатку» of the header. The button is disabled while «Далі» is
  /// still saving the draft (with a real server that takes longer than the
  /// frame that shows the step) and cannot take focus then: it gets focus once
  /// it is enabled again, unless the user has moved focus meanwhile (otherwise
  /// focus would stay nowhere and the first Ctrl+Enter would not create).
  void _focusStep() {
    final step = _index;
    var waiting = false;
    void focus(Duration _) {
      if (!mounted || _index != step) return;
      final primary = FocusManager.instance.primaryFocus;
      final held =
          primary != null &&
          primary.context != null &&
          primary.context!.mounted;
      // If focus went to a control while the step waited for its button, the
      // user's choice stays.
      if (waiting &&
          held &&
          primary is! FocusScopeNode &&
          primary.canRequestFocus &&
          !primary.skipTraversal) {
        return;
      }
      final first =
          firstTraversalNode(_stepFocus) ??
          _primaryFocus.traversalDescendants.firstOrNull;
      if (first != null) {
        first.requestFocus();
        return;
      }
      waiting = true;
      WidgetsBinding.instance.addPostFrameCallback(focus);
    }

    WidgetsBinding.instance.addPostFrameCallback(focus);
  }

  Future<void> _next() async {
    final c = checkStep(_step, d);
    if (!c.ok) {
      setState(() => _check = c);
      return;
    }
    // «Залишки» move on when the server accepts the draft: its error is the one
    // `org.create` would give, and the wizard stays on the step of the field,
    // with focus on it.
    if (_step == SetupStep.balances && await _runPreview() == null) {
      if (!mounted) return;
      if (_previewRefusal case final refusal?) {
        _showRefusal(refusal, preview: true);
        return;
      }
    }
    if (!mounted) return;
    await _goTo(_index + 1);
  }

  Future<void> _create() async {
    final c = checkStep(SetupStep.summary, d);
    if (!c.ok) {
      setState(() => _check = c);
      return;
    }
    // The balance of 00 that the creation would leave, from the server's
    // preview.
    final preview = await _runPreview();
    if (!mounted) return;
    // A profile whose rule closes the difference (a ФОП, to 401) is never
    // unbalanced; the question is about the difference left on 00.
    if (preview?.balance case final b?
        when preview?.balanceClosedTo == null && !b.balanced) {
      // (the draft the answer is for is the draft that is created)
      final go = await showConfirmDialog(
        context,
        key: const Key('setup-unbalanced'),
        title: 'Залишки не збалансовані',
        message:
            '${_balanceWarnings(preview!).join('. ')}.\n\nМожна повернутися й '
            'виправити залишки або створити підприємство як є: тоді Головна '
            'показуватиме попередження про сальдо рахунку 00, доки його не '
            'закриє виправлення залишків.',
        cancelLabel: 'Повернутися',
        confirmLabel: 'Створити все одно',
        confirmKey: const Key('setup-create-anyway'),
      );
      if (!go || !mounted) return;
    }
    setState(() {
      _serverErrors = const [];
      _fieldErrors = const {};
    });
    final api = ref.read(setupApiProvider);
    final policyOptions = ref.read(policyOptionsProvider.future);
    try {
      await _save();
      final result = await api.create(d, policyOptions: await policyOptions);
      await api.clearDraft();
      if (!mounted) return;
      reloadClientState(ref);
      await ref
          .read(selectedOrganizationIdProvider.notifier)
          .select(result.org);
      if (!mounted) return;
      final start = d.startPeriod;
      if (start != null) {
        await ref.read(workingPeriodProvider.notifier).set(start);
      }
      if (!mounted) return;
      // The entries the server posted: those «Підсумок» showed.
      final posted = result.postings;
      // What the parts say to set up after the wizard.
      final tips = d.parts.all.map((p) => p.nextSteps?.call(d)).nonNulls;
      String? chosen;
      if (result.warnings.isNotEmpty ||
          result.created.isNotEmpty ||
          tips.isNotEmpty) {
        chosen = await showAppDialog<String>(
          context,
          builder: (context) => AppDialog(
            key: const Key('setup-result'),
            title: result.warnings.isEmpty
                ? 'Підприємство створено'
                : 'Підприємство створено з попередженнями',
            dismiss: DialogDismiss.close,
            dismissKey: const Key('setup-result-close'),
            // What was created, the balance of the opening, the warnings:
            // `status:setup-result-created`, `status:setup-result-balance`,
            // `status:setup-result-warnings`, the entries
            // `grid:setup-posted`.
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (result.created.isNotEmpty)
                  _messages('setup-result-created', [
                    const Text('Створено:'),
                    for (final c in result.created)
                      Text('• ${c.describe(_typeLabel(c), _createdLabels)}'),
                  ]),
                if (result.balance case final b?)
                  Padding(
                    padding: const EdgeInsets.only(top: DsSpace.md),
                    child: _messages('setup-result-balance', [
                      Text(
                        'Введення залишків: дебет ${Fmt.amount(b.dr)}, '
                        'кредит ${Fmt.amount(b.cr)}'
                        '${b.balanced ? ' — збалансовано' : ', різниця ${Fmt.amount(b.difference)}'}',
                      ),
                    ]),
                  ),
                if (posted.isNotEmpty) ...[
                  const SizedBox(height: DsSpace.md),
                  const Text('Проводки створених документів:'),
                  const SizedBox(height: DsSpace.xs),
                  _postingsTable(
                    posted,
                    key: const Key('setup-posted'),
                    semanticsId: 'setup-posted',
                  ),
                ],
                if (result.warnings.isNotEmpty) ...[
                  const SizedBox(height: DsSpace.md),
                  _messages('setup-result-warnings', [
                    const Text('Попередження:'),
                    const SizedBox(height: DsSpace.xs),
                    ServerNotices(result.warnings, dense: true),
                  ]),
                ],
                for (final t in tips) ...[
                  const SizedBox(height: DsSpace.md),
                  _nextSteps(context, t),
                ],
              ],
            ),
          ),
        );
      }
      if (!mounted) return;
      // Where a part leads (the migration of the balances from BAS / 1С), else
      // the dashboard.
      final next =
          d.parts.all.map((p) => p.afterCreate?.call(d)).nonNulls.firstOrNull ??
          (
            message: 'Підприємство «${d.str('requisites.shortName')}» створено',
            location: AppRoutes.dashboard,
          );
      showInfoSnack(context, next.message);
      // «Відкрити» of a hint leads to its screen instead
      context.go(chosen ?? next.location);
    } on RpcException catch (e) {
      if (!mounted) return;
      _showRefusal(e);
    }
  }

  /// Shows a rejection of `org.create` or `setup.preview`: its lines on the
  /// step, a field error under its field, on the step of the first one, with
  /// focus on it. [preview] marks a rejection of `setup.preview` («Далі» of
  /// «Залишки»): if it leads to «Залишки» or «Підсумок», that step lists it
  /// itself (the band of 00, always for the current draft), so it is not also
  /// kept under the step. A line kept there would go stale once the field is
  /// changed («Вкажіть ЄСВ…» would stay under «ЄСВ 30 000,00 більший…»).
  ///
  /// [at] is the draft path of the error whose line the user opened
  /// ([_previewErrorTexts]): the wizard goes to its field, not to that of the
  /// first error.
  void _showRefusal(RpcException e, {bool preview = false, String? at}) {
    final errors = ValidationErrors.of(e).all;
    setState(() {
      _serverErrors = e.code == RpcErrorCode.methodNotFound
          ? const [
              'Сервер ще не вміє створювати підприємство майстром '
                  '(потрібна новіша версія ledgerd). Чернетку збережено.',
            ]
          : setupErrorLines(e.message, [
              for (final m in errors) (field: m.fieldPath, message: m.message),
            ], d);
      // A field error leads to the step where the field is entered and
      // is shown under that field.
      final refs = [
        for (final m in errors) (setupFieldOfPath(m.fieldPath, d), m),
      ];
      _fieldErrors = {for (final (ref, m) in refs) ?ref?.field: m.message};
      final first = at == null
          ? refs.map((r) => r.$1?.step).whereType<SetupStep>().firstOrNull
          : setupStepOfPath(at, d);
      final step = first == null ? -1 : _steps.indexOf(first);
      if (e.isValidation && step >= 0) _index = step;
      if (preview &&
          (_step == SetupStep.balances || _step == SetupStep.summary)) {
        _serverErrors = const [];
      }
    });
    _focusErrors(only: setupFieldOfPath(at, d)?.field);
  }

  /// The lines of the refusal of `setup.preview`: a line about a field is a
  /// link to it (Tab and Enter, or a click), which opens its step, its tab of
  /// «Залишки» and the field itself. The lines stand under every tab, so
  /// otherwise the error of a row of «Гроші» would be read on «Дохід з початку
  /// року» with no way to it.
  List<Widget> _previewErrorTexts(List<SetupErrorLine> lines) {
    final color = Theme.of(context).colorScheme.error;
    return [
      for (final (i, l) in lines.indexed)
        if ((l.path, _previewRefusal) case (final path?, final refusal?)
            when setupStepOfPath(path, d) != SetupStep.summary)
          Align(
            alignment: Alignment.centerLeft,
            child: keyedAction(
              TextButton(
                key: Key('setup-open-error-$i'),
                onPressed: () => _showRefusal(refusal, preview: true, at: path),
                child: Text(
                  l.text,
                  style: TextStyle(
                    color: color,
                    decoration: TextDecoration.underline,
                    decorationColor: color,
                  ),
                ),
              ),
            ),
          )
        else
          Text(l.text, style: TextStyle(color: color)),
    ];
  }

  /// After `org.create` rejects the draft, focus is placed at once (otherwise
  /// it would be nowhere and Ctrl+Enter would do nothing). A table with an
  /// error is shown (bank accounts or activities) with the cursor on its first
  /// wrong cell; for a row of «Залишки» with an error, its tab, with the cursor
  /// in the wrong field of the row (otherwise a customer's country error would
  /// open «Гроші»). Otherwise the first field of the step with an error, in Tab
  /// order, gets focus; an error that names no field of the step leaves focus
  /// in its first field. With [only], the field of that key is the one.
  void _focusErrors({String? only}) {
    final step = _index;
    final wrong = only == null ? _fieldErrors.keys.toList() : [only];
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _index != step) return;
      final tables = _tablesKey.currentState;
      tables?.revealErrors(_fieldErrors);
      // The tab of the first row of «Залишки» with an error.
      final tab = wrong
          .map((k) => balanceTabOfField(k, d))
          .nonNulls
          .firstOrNull;
      final at = tab == null ? -1 : _balanceTabs.indexOf(tab);
      final tabs = _balanceTabsController;
      if (_step == SetupStep.balances && tabs != null && at >= 0) {
        tabs.index = at;
      }
      // The tab just opened builds its rows in its first frames: the field is
      // looked for a few frames.
      var frames = 0;
      void focusField(Duration _) {
        if (!mounted || _index != step) return;
        final node = _fieldNode(
          (name, path) => wrong.contains(name) || wrong.contains(path),
        );
        if (node != null) {
          node.requestFocus();
          return;
        }
        if (tab != null && ++frames < 30) {
          WidgetsBinding.instance
            ..addPostFrameCallback(focusField)
            ..scheduleFrame();
          return;
        }
        if (tables != null && tables.focusFirstError(_fieldErrors)) return;
        _focusStep();
      }

      WidgetsBinding.instance.addPostFrameCallback(focusField);
    });
  }

  /// The focus node of the first field of the step, in Tab order, that
  /// [matches]: by the name of a form field (its path in the draft) or by the
  /// path of a field of a row (the key `setup-<path>` of its editor:
  /// `balances.customers.<uid>.country`).
  FocusNode? _fieldNode(bool Function(String name, String? path) matches) {
    for (final node in _stepFocus.traversalDescendants) {
      final editor = node.context?.findAncestorWidgetOfExactType<FieldEditor>();
      if (editor == null) continue;
      final key = editor.key;
      final path = key is ValueKey<String> && key.value.startsWith('setup-')
          ? key.value.substring('setup-'.length)
          : null;
      if (matches(editor.meta.name, path)) return node;
    }
    return null;
  }

  /// After the frame that builds it, focuses the row field at [path]
  /// (`balances.customers.<uid>.amountCur`): a cell that a choice in the row
  /// has just brought («Борг у валюті» after «Валюта»), which Enter goes to
  /// after the choice.
  void _focusRowFieldAfterBuild(String path) {
    var frames = 0;
    void focus(Duration _) {
      if (!mounted) return;
      final node = _fieldNode((_, p) => p == path);
      if (node != null) {
        node.requestFocus();
      } else if (++frames < 5) {
        WidgetsBinding.instance
          ..addPostFrameCallback(focus)
          ..scheduleFrame();
      }
    }

    WidgetsBinding.instance
      ..addPostFrameCallback(focus)
      ..scheduleFrame();
  }

  /// The warnings about the balance of 00 that the preview gave
  /// (`draft.balances`: «Залишки не збалансовані…», «Сальдо рахунку 00 —…»).
  List<String> _balanceWarnings(SetupResult preview) => [
    for (final w in preview.warnings)
      if (w.field == 'draft.balances') w.message,
  ];

  /// The table `grid:<semanticsId>/<r>/<doc|dr|cr|amount|content>` of the
  /// entries of the documents the wizard creates, as the server posts them
  /// (`postings` of `setup.preview` and `org.create`).
  Widget _postingsTable(
    List<SetupPosting> postings, {
    required Key key,
    required String semanticsId,
  }) {
    final rows = [
      for (final p in postings)
        for (final e in p.entries) (p, e),
    ];
    return SimpleTable(
      key: key,
      semanticsId: semanticsId,
      columns: [
        const SimpleColumn('№', width: FixedColumnWidth(40), numeric: true),
        if (postings.length > 1)
          const SimpleColumn(
            'Документ',
            width: FixedColumnWidth(230),
            id: 'doc',
          ),
        const SimpleColumn('Дт', width: FixedColumnWidth(70), id: 'dr'),
        const SimpleColumn('Кт', width: FixedColumnWidth(70), id: 'cr'),
        const SimpleColumn(
          'Сума',
          width: FixedColumnWidth(140),
          numeric: true,
          id: 'amount',
        ),
        const SimpleColumn('Зміст', id: 'content'),
      ],
      rows: [
        for (final (i, (p, e)) in rows.indexed)
          [
            SimpleCell('${i + 1}'),
            if (postings.length > 1) SimpleCell('${p.title} ${p.number}'),
            SimpleCell(e.dr),
            SimpleCell(e.cr),
            SimpleCell(Fmt.amount(e.amount)),
            SimpleCell(e.describe),
          ],
      ],
    );
  }

  /// «Почати спочатку»: clears the answers (the action has asked first).
  Future<void> _startOver() async {
    _autosave?.cancel();
    _dirty = false;
    setState(() {
      _draft = SetupDraft(_api.parts);
      _index = 0;
      _restored = false;
      _profileOfNewKind = true;
      _check = null;
    });
    await _api.clearDraft();
  }

  static String shortNameOf(String full) {
    var s = full.trim();
    const forms = {
      'товариство з обмеженою відповідальністю': 'ТОВ',
      'приватне підприємство': 'ПП',
      'приватне акціонерне товариство': 'ПрАТ',
      'акціонерне товариство': 'АТ',
      'фізична особа — підприємець': 'ФОП',
      'фізична особа-підприємець': 'ФОП',
      'фізична особа - підприємець': 'ФОП',
    };
    for (final e in forms.entries) {
      final i = s.toLowerCase().indexOf(e.key);
      if (i >= 0) {
        s = s.replaceRange(i, i + e.key.length, e.value);
        break;
      }
    }
    return s.length > 150 ? s.substring(0, 150) : s;
  }

  Widget _stepBody() => switch (_step) {
    SetupStep.kind => _scrolled(_kindStep()),
    SetupStep.requisites => _requisitesStep(),
    SetupStep.tax => _scrolled(_taxStep()),
    SetupStep.policy => _scrolled(_policyStep()),
    SetupStep.chart => _scrolled(_chartStep()),
    SetupStep.start => _scrolled(_startStep()),
    SetupStep.balances => _balancesStep(),
    SetupStep.summary => _summaryStep(),
    // A module step shows the body of its part.
    final step => _scrolled(d.parts.ownStep(step)!.body!(_partContext)),
  };

  /// The names for the objects of the module types that `org.create` reports as
  /// created ([SetupPart.created]).
  Map<String, String> get _createdLabels => {
    for (final p in d.parts.all) ...p.created,
  };

  /// A step in one vertical scroll; its first row of fields keeps room over it
  /// for the thick outline of a field with the keyboard, which a scrolled
  /// viewport would clip ([DsForm.labelRoom]).
  static Widget _scrolled(Widget step) => SingleChildScrollView(
    padding: const EdgeInsets.only(top: DsForm.labelRoom),
    child: step,
  );

  @override
  Widget build(BuildContext context) {
    // The metadata that the steps and the result read (the fields of a party of
    // «Залишки», the names of the created objects) is loaded from the start,
    // not when a step first asks: otherwise a row that gained its fields after
    // an `org.create` error would lose the cursor, and the result would name
    // the objects without their types. The accounting policy options too, so
    // the step «Облікова політика» opens with focus on its first option, not on
    // a field below them.
    ref
      ..watch(documentTypesProvider)
      ..watch(policyOptionsProvider);
    final catalogTypes = ref.watch(catalogTypesProvider).value;
    if (_loadError != null) {
      return PageFrame(
        title: 'Нова організація',
        child: ErrorPanel(
          error: _loadError!,
          onRetry: () {
            setState(() => _loadError = null);
            unawaited(_load());
          },
        ),
      );
    }
    if (_draft == null) return const LoadingIndicator();
    // The card `organization` words the requisites for the kind of the draft.
    d.organizationType = catalogTypes
        ?.where((t) => t.code == 'organization')
        .firstOrNull;
    _askTaxOptions();
    _askDefaults();
    _askBalanceTables();
    final theme = Theme.of(context);
    final steps = _steps;
    final last = _index == steps.length - 1;
    final check = _check;
    final phone = DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width);
    return ActionHost(
      actions: _actions(last: last),
      child: PageFrame(
        title: 'Нова організація',
        subtitle: 'Крок ${_index + 1} з ${steps.length}: ${_step.label}',
        actions: const [
          // «⋮» of the host is for the actions that no button shows («Додати
          // рядок» has its own): there are none, so it takes no space.
          Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              ActionButtons(only: ['startOver']),
              ActionMoreButton(),
            ],
          ),
        ],
        child: phone
            ? Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  _stepStrip(steps),
                  const Divider(height: 1),
                  Expanded(child: _panel(theme, check, phone: true)),
                ],
              )
            : Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  SizedBox(width: 240, child: _stepList(steps)),
                  const VerticalDivider(width: 1),
                  Expanded(child: _panel(theme, check)),
                ],
              ),
      ),
    );
  }

  /// The list of steps beside the panel (on a tablet or desktop). The step list
  /// and the step's fields are separate groups: Enter / Tab go through the
  /// fields of the step and then to «Далі», not to the step beside the field.
  Widget _stepList(List<SetupStep> steps) {
    return Builder(
      // The steps wait while «Створити» runs.
      builder: (context) {
        final busy = ActionHost.of(context).busy;
        return FocusTraversalGroup(
          child: ListView(
            padding: const EdgeInsets.symmetric(vertical: 8),
            children: [
              for (final (i, s) in steps.indexed)
                // `tab:setup-step-<name>`: the steps switch what
                // the panel shows, as tabs do.
                withSemanticsId(
                  'tab:setup-step-${s.name}',
                  ListTile(
                    key: Key('setup-step-${s.name}'),
                    dense: true,
                    selected: i == _index,
                    leading: _StepNumber(
                      number: i + 1,
                      done: i < _index,
                      current: i == _index,
                    ),
                    title: Text(
                      s.label,
                      style: i == _index ? DsText.strong(context) : null,
                    ),
                    // Always a callback: a step is a button in the semantics
                    // tree even while an action runs. A tile without one is a
                    // plain node, and the web engine would drop the identifier
                    // of the node when its role came back
                    // (`SemanticsFocusKeeper`).
                    onTap: () {
                      if (!busy) unawaited(_goTo(i));
                    },
                  ),
                ),
            ],
          ),
        );
      },
    );
  }

  /// On a phone ([DsBreakpoint.isPhone]) the steps are a line of tabs above the
  /// panel, scrolled to the current one, so that the fields get the whole width
  /// (a 240 px column would leave the fields 100). The same keys and nodes
  /// (`tab:setup-step-<name>`) as in [_stepList].
  Widget _stepStrip(List<SetupStep> steps) {
    return Builder(
      builder: (context) {
        final busy = ActionHost.of(context).busy;
        return KeyedSubtree(
          key: const Key('setup-steps-strip'),
          child: AppTabBar(
            tabs: [
              for (final (i, s) in steps.indexed)
                AppTab(
                  '${i + 1}. ${s.label}',
                  key: Key('setup-step-${s.name}'),
                  icon: i < _index ? DsIcons.tick : null,
                ),
            ],
            selected: _index,
            onSelected: (i) {
              if (!busy) unawaited(_goTo(i));
            },
          ),
        );
      },
    );
  }

  /// The step, its messages and «Назад» / «Далі». On a phone the messages take
  /// at most a third of the screen and scroll, so «Далі» stays in sight.
  Widget _panel(ThemeData theme, StepCheck? check, {bool phone = false}) {
    return FocusTraversalGroup(
      child: Focus(
        focusNode: _panelFocus,
        child: Padding(
          // A phone: the fields take the width of the screen.
          padding: phone
              ? const EdgeInsets.fromLTRB(
                  DsSpace.lg,
                  DsSpace.md,
                  DsSpace.lg,
                  DsSpace.md,
                )
              : DsPage.body,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (_restored && _index == 0)
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: Text(
                    'Продовжено збережену чернетку майстра.',
                    style: DsText.muted(context),
                  ),
                ),
              Expanded(
                child: phone
                    ? Focus(focusNode: _stepFocus, child: _stepBody())
                    : DsCard(
                        clipBehavior: Clip.antiAlias,
                        child: Padding(
                          padding: const EdgeInsets.all(DsSpace.xl),
                          child: Focus(
                            focusNode: _stepFocus,
                            child: _stepBody(),
                          ),
                        ),
                      ),
              ),
              if (!phone) const SizedBox(height: DsSpace.lg),
              // Why «Далі» / «Створити» refused, the warnings
              // of the step and the answer of the server:
              // `status:setup-errors`, `status:setup-warnings`,
              // `status:setup-server-errors`.
              ..._fitMessages(phone, [
                if (check != null && check.errors.isNotEmpty)
                  _messages('setup-errors', [
                    for (final e in check.errors)
                      Text(e, style: TextStyle(color: theme.colorScheme.error)),
                  ]),
                if (_step != SetupStep.balances &&
                    checkStep(_step, d).warnings.isNotEmpty)
                  _messages('setup-warnings', [
                    for (final w in checkStep(_step, d).warnings)
                      Text(
                        '⚠ $w',
                        style: TextStyle(color: theme.colorScheme.tertiary),
                      ),
                  ]),
                if (_serverErrorsToShow case final shown when shown.isNotEmpty)
                  _messages('setup-server-errors', [
                    for (final (i, e) in shown.indexed)
                      Text(
                        e,
                        key: ValueKey('setup-server-error-$i'),
                        style: TextStyle(color: theme.colorScheme.error),
                      ),
                  ]),
              ]),
              const SizedBox(height: 12),
              // Enter in the last field of a step goes to «Далі» («Створити»),
              // not to «Назад», which stands first in the row: the next Enter
              // must not take the step back.
              FocusTraversalGroup(
                policy: OrderedTraversalPolicy(),
                child: _buttonsRow(phone, [
                  FocusTraversalOrder(
                    order: const NumericFocusOrder(2),
                    child: FocusTraversalGroup(
                      child: const ActionButtons(only: ['back']),
                    ),
                  ),
                  FocusTraversalOrder(
                    order: const NumericFocusOrder(1),
                    child: FocusTraversalGroup(
                      child: Focus(
                        focusNode: _primaryFocus,
                        child: const ActionButtons(only: ['next', 'create']),
                      ),
                    ),
                  ),
                ]),
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// «Назад» and «Далі» in a row; on a phone the row wraps.
  static Widget _buttonsRow(bool phone, List<Widget> buttons) => phone
      ? Wrap(
          spacing: ActionBar.spacing,
          runSpacing: DsSpace.sm,
          children: buttons,
        )
      : Row(
          children: [
            buttons.first,
            const SizedBox(width: ActionBar.spacing),
            ...buttons.skip(1),
          ],
        );

  /// The messages under the step: on a phone, in a scrolling box at most a
  /// third of the screen tall, so that «Далі» stays in sight under them.
  List<Widget> _fitMessages(bool phone, List<Widget> messages) {
    if (!phone || messages.isEmpty) return messages;
    return [
      ConstrainedBox(
        constraints: BoxConstraints(
          maxHeight: MediaQuery.sizeOf(context).height / 3,
        ),
        child: SingleChildScrollView(
          key: const Key('setup-messages-scroll'),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: messages,
          ),
        ),
      ),
    ];
  }

  /// A part's «Що налаштувати …» hint in the wizard result ([SetupTips]): its
  /// items, each with «Відкрити», which closes the dialog and takes the wizard
  /// to its screen.
  Widget _nextSteps(BuildContext context, SetupTips t) =>
      _messages('setup-result-next.${t.id}', [
        Text(t.title, style: const TextStyle(fontWeight: DsFontWeight.strong)),
        const SizedBox(height: DsSpace.xs),
        for (final tip in t.tips)
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Expanded(child: Text('• ${tip.label}: ${tip.text}')),
              const SizedBox(width: DsSpace.sm),
              keyedAction(
                TextButton(
                  key: Key('setup-next-${tip.id}'),
                  onPressed: () => Navigator.of(context).pop(tip.location),
                  child: const Text('Відкрити'),
                ),
              ),
            ],
          ),
      ]);

  /// The [lines] of messages under the step as the node `status:<id>`.
  Widget _messages(String id, List<Widget> lines) => withSemanticsId(
    'status:$id',
    Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: lines),
  );

  /// «Назад», «Далі» (Ctrl+Enter; «Створити» on the last step) and «Почати
  /// спочатку» (which asks first).
  List<AppAction> _actions({required bool last}) => [
    AppAction(
      id: 'back',
      label: 'Назад',
      enabled: _index > 0,
      disabledReason: 'Це перший крок майстра',
      run: () async {
        await _goTo(_index - 1);
        return null;
      },
    ),
    if (!last)
      AppAction(
        id: 'next',
        label: 'Далі',
        primary: true,
        shortcut: AppCommands.submit,
        run: () async {
          await _next();
          return null;
        },
      )
    else
      AppAction(
        id: 'create',
        label: 'Створити',
        icon: DsIcons.tick,
        primary: true,
        shortcut: AppCommands.submit,
        run: () async {
          await _create();
          return null;
        },
      ),
    // Ins on the step «Залишки» (no button: «Додати рядок» of each tab).
    if (_step == SetupStep.balances)
      AppAction(
        id: 'addRow',
        label: 'Додати рядок',
        shortcut: AppCommands.create,
        run: () async {
          _addBalanceRow();
          return null;
        },
      ),
    AppAction(
      id: 'startOver',
      label: 'Почати спочатку',
      destructive: true,
      confirm: 'Усі відповіді майстра буде очищено.',
      run: () async {
        await _startOver();
        return null;
      },
    ),
  ];
}

/// The number of a step of the wizard: of ink on the step at work, with a line
/// round the steps to come; a step gone through has a tick instead of it.
class _StepNumber extends StatelessWidget {
  const _StepNumber({
    required this.number,
    required this.done,
    required this.current,
  });

  final int number;
  final bool done;
  final bool current;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final ink = current ? scheme.onPrimary : scheme.onSurfaceVariant;
    return SizedBox.square(
      dimension: DsWorkspace.signalNumberMin,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: current ? scheme.primary : null,
          border: Border.all(color: current ? scheme.primary : scheme.outline),
          borderRadius: BorderRadius.circular(
            DsShape.of(context).radiusControl,
          ),
        ),
        child: Center(
          child: done
              ? Icon(DsIcons.tick, size: DsSize.iconSm, color: ink)
              : Text(
                  '$number',
                  style: DsText.caption(context)
                      .copyWith(color: ink, fontWeight: DsFontWeight.strong),
                ),
        ),
      ),
    );
  }
}
