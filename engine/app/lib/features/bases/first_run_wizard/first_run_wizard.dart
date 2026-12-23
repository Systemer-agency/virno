import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/models/meta.dart';
import '../../../core/providers.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_target/action_target.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/first_focus.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/tab_order.dart';
import '../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../../../core/validation/form_validation.dart';
import '../../../core/validation/validation_errors.dart';
import '../../../shell/routes.dart';
import '../../auth/auth_api.dart';
import '../../auth/auth_controller.dart';
import '../../auth/new_password.dart';
import '../../auth/server_admin.dart';
import '../../auth/server_password_dialog/server_password_dialog.dart';
import '../../setup/setup_api.dart';
import '../../setup/setup_start.dart';
import '../base_dialogs/base_dialogs.dart';
import '../base_period.dart';
import '../base_session.dart';
import '../bases_api.dart';
import '../demo_fill.dart';
import 'first_run_choices.dart';
import 'first_run_fields.dart';
import 'first_run_frame.dart';
import 'first_run_making.dart';

export 'first_run_frame.dart' show FirstRunFrame;

/// Where the ready-made company goes.
enum FirstRunTarget {
  /// A new database is created and opened (`infobase.create`).
  newBase,

  /// The open database has no organization yet (a new or reset database), so it
  /// is filled in place (`demo.seed`).
  currentBase,
}

/// A step of [FirstRunWizard]: one question, one screen.
enum FirstRunStep {
  /// «Пароль адміністратора програми»: only while the server has none, or
  /// has one this client does not hold.
  admin,

  /// «З чого почнемо?»: a ready-made company or one's own.
  start,

  /// «Яка компанія ближча до вашої?».
  demo,

  /// «Як називається ваша компанія?».
  own,

  /// «Хто працюватиме в базі?»: the first user of the new database.
  user,
}

/// What the step [FirstRunStep.admin] asks.
enum _AdminTask {
  /// Nothing: the password is already held, or this server asks for none.
  none,

  /// The first password of the program (the first start on this computer).
  first,

  /// The password set before.
  enter,
}

const _adminPassword = FieldMeta(
  name: 'adminPassword',
  label: 'Пароль адміністратора програми',
  kind: FieldKind.string,
  masked: true,
  hint: 'Щонайменше $minPasswordLength символів',
);

const _adminRepeat = FieldMeta(
  name: 'adminRepeat',
  label: 'Ще раз той самий пароль',
  kind: FieldKind.string,
  masked: true,
);

/// An existing password: its length is not checked here.
const _adminEnter = FieldMeta(
  name: 'adminPassword',
  label: 'Пароль адміністратора програми',
  kind: FieldKind.string,
  masked: true,
);

const _company = FieldMeta(
  name: 'company',
  label: 'Назва компанії',
  kind: FieldKind.string,
  hint: 'Наприклад: ТОВ «Сонях» або ФОП Коваль О. І.',
);

/// «Назва бази» of a ready company, under «Більше налаштувань».
const _baseName = FieldMeta(
  name: 'baseName',
  label: 'Назва бази',
  kind: FieldKind.string,
);

/// [_baseName] with the template's suggested name as its hint, which is what an
/// empty field gives.
FieldMeta _baseNameWithHint(String? suggested) => FieldMeta(
  name: _baseName.name,
  label: _baseName.label,
  kind: _baseName.kind,
  hint: suggested,
);

const _userName = FieldMeta(
  name: 'name',
  label: 'Ваше ім\'я',
  kind: FieldKind.string,
  hint: 'Наприклад: Олена Коваль',
);

const _userPassword = FieldMeta(
  name: 'password',
  label: 'Ваш пароль для входу',
  kind: FieldKind.string,
  masked: true,
  hint: 'Щонайменше $minPasswordLength символів',
);

/// The first start and every later new database, step by step:
/// [the password of the program administrator] → a ready-made company or one's
/// own → which one → who works in it → the database is created and opened,
/// without a second sign-in. One question per screen; «Назад» loses nothing;
/// the main button is in the same place on the same card at every step
/// ([FirstRunFrame]).
///
/// The same steps are reached from an empty registry, from «Створити базу…» of
/// «Керування базами» and from a database that cannot be opened. In an open
/// database without an organization ([FirstRunTarget.currentBase]) there are
/// two steps: a ready-made company fills the database, one's own goes to «Нова
/// організація».
///
/// Nothing is written before the last step: the administrator password typed at
/// the first start is set on the server together with the first database, so a
/// wizard closed halfway leaves the program as it was, and nobody finds it
/// locked by a password they do not remember. Passwords are kept only in the
/// memory of the wizard.
class FirstRunWizard extends ConsumerStatefulWidget {
  const FirstRunWizard({
    super.key,
    required this.target,
    this.dataDir,
    this.name,
    this.onBack,
    this.frameActions = const [],
    this.reports = false,
  });

  final FirstRunTarget target;

  /// Where the databases are kept, for the step of the choice.
  final String? dataDir;

  /// «Нова база» before the counter of the steps; `null`: the first start.
  final String? name;

  /// «Назад» of the first step: to where the wizard was opened from (the list
  /// of the databases, the login form); `null`: there is nowhere to go back to
  /// (the first start).
  final VoidCallback? onBack;

  /// Icon buttons of the frame (a report of a problem).
  final List<Widget> frameActions;

  /// Whether one of [frameActions] reports a problem; if so, a failure message
  /// names it.
  final bool reports;

  @override
  ConsumerState<FirstRunWizard> createState() => _FirstRunWizardState();
}

/// The program on somebody's computer (`ledgerd app`), not a server.
final _onOwnComputer = systemInfoProvider.select(
  (i) => i.value?.isAppMode ?? false,
);

class _FirstRunWizardState extends ConsumerState<FirstRunWizard> {
  _AdminTask _admin = _AdminTask.none;
  FirstRunStep? _step;

  /// The path chosen at [FirstRunStep.start]. Until one is chosen, Enter takes
  /// the ready-made company for the first database, and one's own for later
  /// ones and for an open one (it was created empty for that). Both paths are
  /// equally long, so the step counter does not change.
  late bool _own = !_newBase || _hasBases;

  /// The user went on from the first step: what the steps are is settled.
  bool _moved = false;

  final _host = GlobalKey<ActionHostState>();
  final _adminModel = FormModel(fields: const [_adminPassword, _adminRepeat]);
  final _companyModel = FormModel(fields: const [_company]);
  final _baseNameModel = FormModel(fields: const [_baseName]);
  late final FormModel _userModel;
  final _forms = <String, GlobalKey<FormBuilderState>>{};

  final _demoCardFocus = FocusNode(debugLabel: 'first-run-demo');
  final _ownCardFocus = FocusNode(debugLabel: 'first-run-own');

  /// A focus node for the radio button of each ready-made company, so the focus
  /// follows ↑ and ↓ and does not jump when the choice changes.
  final _companyFocus = <String, FocusNode>{};

  String? _template;
  int? _year;
  DemoVolume _volume = DemoVolume.full;

  /// «Більше налаштувань» of the ready company is open.
  bool _more = false;
  final _moreKey = GlobalKey();
  final _moreFocus = FocusNode(
    debugLabel: 'first-run-more',
    canRequestFocus: false,
    skipTraversal: true,
  );

  /// The password the server has already accepted as the first one, although
  /// the steps after it failed; a newly typed one changes it.
  String? _adminSaved;

  /// The current progress of creating the database; `null` when it is not being
  /// created.
  ({List<String> stages, int current, String? note})? _making;

  /// Why the database was not created, when the reason concerns no field. It
  /// stays on the step until the next attempt, because a self-dismissing bar at
  /// the bottom would go unnoticed and cover the buttons.
  Object? _failure;
  final _footFocus = FocusNode(
    debugLabel: 'first-run-foot',
    canRequestFocus: false,
    skipTraversal: true,
  );

  /// The database has been created, so leaving asks no confirmation.
  bool _used = false;

  @override
  void initState() {
    super.initState();
    _userModel = FormModel(
      fields: const [_userName, _userPassword],
      // The signed-in user creating another database is its first user too: his
      // name is offered, the password of the new database is his to type.
      initial: {'name': ?ref.read(authProvider).user?.name},
    );
    _resuming = !_newBase;
    if (_resuming) unawaited(_resume());
  }

  /// Whether the wizard is asking the open database if its «Нова організація»
  /// was started.
  late bool _resuming;

  /// A database whose «Нова організація» was started and left resumes it: its
  /// draft is waiting on the server, and asking «З чого почнемо?» again would
  /// look as if everything typed were lost.
  Future<void> _resume() async {
    var begun = false;
    try {
      begun = await ref.read(setupApiProvider).loadDraft() != null;
    } on RpcException {
      // Falls back to the steps: «Нова організація» reports the problem itself.
    }
    if (!mounted) return;
    if (begun) {
      _used = true;
      context.go(AppRoutes.setup);
      return;
    }
    setState(() => _resuming = false);
    _focusStep();
  }

  @override
  void dispose() {
    _adminModel.dispose();
    _companyModel.dispose();
    _baseNameModel.dispose();
    _userModel.dispose();
    _demoCardFocus.dispose();
    _ownCardFocus.dispose();
    for (final node in _companyFocus.values) {
      node.dispose();
    }
    _moreFocus.dispose();
    _footFocus.dispose();
    super.dispose();
  }

  // --- the steps ------------------------------------------------------------

  bool get _newBase => widget.target == FirstRunTarget.newBase;

  /// Whether some database already exists, so this one is not the first.
  bool get _hasBases =>
      ref.read(basesRegistryProvider).value?.bases.isNotEmpty ?? false;

  /// On a server with users, the new database gets its first user here, even
  /// when somebody is signed in, because that person's password in the new
  /// database is not known.
  bool get _asksUser =>
      _newBase && ref.read(authProvider).phase != AuthPhase.open;

  List<FirstRunStep> get _steps => [
    if (_admin != _AdminTask.none) FirstRunStep.admin,
    FirstRunStep.start,
    if (_own) FirstRunStep.own else FirstRunStep.demo,
    if (_asksUser) FirstRunStep.user,
  ];

  /// The state of the server decides what the first step asks; the step follows
  /// that state until the user moves on.
  void _settle(ServerAdminStatus? status) {
    if (_moved) return;
    final held = ref.read(serverAdminProvider) != null;
    _admin = !_newBase || status == null || status.unavailable
        ? _AdminTask.none
        : status.canSetFirst
        ? _AdminTask.first
        : held
        ? _AdminTask.none
        : _AdminTask.enter;
    final first = _steps.first;
    if (_step == first) return;
    _step = first;
    _focusStep();
  }

  GlobalKey<FormBuilderState> _formOf(String field) =>
      _forms.putIfAbsent(field, GlobalKey<FormBuilderState>.new);

  FocusNode _focusOfCompany(String code) => _companyFocus.putIfAbsent(
    code,
    () => FocusNode(debugLabel: 'first-run-company-$code'),
  );

  void _focusField(String field) =>
      _formOf(field).currentState?.focusField(field);

  /// Moves the keyboard to what the step asks, after the frame that shows it.
  /// In the browser the page may appear before the window has the keyboard, so
  /// `autofocus` alone is not enough.
  void _focusStep() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (!mounted || _making != null) return;
    switch (_step) {
      case FirstRunStep.admin:
        _focusField(_adminPassword.name);
      case FirstRunStep.start:
        (_own ? _ownCardFocus : _demoCardFocus).requestFocus();
      case FirstRunStep.demo:
        _template == null
            ? firstTraversalNode(_footFocus)?.requestFocus()
            : _focusOfCompany(_template!).requestFocus();
      case FirstRunStep.own:
        _focusField(_company.name);
      case FirstRunStep.user:
        _focusField(
          _text(_userModel, _userName).isEmpty
              ? _userName.name
              : _userPassword.name,
        );
      case null:
    }
  });

  void _go(FirstRunStep step) {
    setState(() {
      _moved = true;
      _step = step;
      _failure = null;
    });
    _focusStep();
  }

  /// The database was not created: the step returns with the reason and the
  /// keyboard on the button that retries, not in a field, where a selected
  /// password would look like the culprit.
  void _fail(Object error) {
    setState(() {
      _making = null;
      _failure = error;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) firstTraversalNode(_footFocus)?.requestFocus();
    });
  }

  static String _text(FormModel model, FieldMeta field) =>
      model.values[field.name]?.toString() ?? '';

  /// The messages under the fields of [model] on [step] and the focus on the
  /// first of them; `false`: for the caller to stop at.
  bool _refuse(
    FirstRunStep step,
    FormModel model,
    List<FieldMessage> messages,
  ) {
    if (messages.isEmpty) {
      model.errors = null;
      return true;
    }
    setState(() {
      _making = null;
      _failure = null;
      _step = step;
    });
    model.errors = ValidationErrors.of(clientValidationError(messages));
    if (messages.first.field case final field?) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _focusField(field);
      });
    }
    return false;
  }

  // --- «Далі» and «Назад» ---------------------------------------------------

  /// «Далі» (Enter): checks the step's answer and moves to the next step; after
  /// the last one, creates the database.
  Future<String?> _next() async {
    final ok = switch (_step) {
      FirstRunStep.demo => _checkDemo(),
      FirstRunStep.own => _checkCompany(),
      FirstRunStep.user => _checkUser(),
      FirstRunStep.start || null => true,
      FirstRunStep.admin => await _checkAdmin(),
    };
    if (!ok || !mounted) return null;
    final steps = _steps;
    final at = steps.indexOf(_step!);
    if (at < steps.length - 1) {
      _go(steps[at + 1]);
      return null;
    }
    return _create();
  }

  Future<String?> _back() async {
    final steps = _steps;
    final at = steps.indexOf(_step!);
    if (at > 0) {
      _go(steps[at - 1]);
      return null;
    }
    final leave = widget.onBack;
    if (leave == null) return null;
    if (_dirty) {
      final choice = await showUnsavedChangesDialog(
        context,
        title: _leaveTitle,
        message: _leaveMessage,
        canSave: false,
        keyPrefix: 'page-unsaved',
      );
      if (choice == null || !mounted) return null;
    }
    leave();
    return null;
  }

  /// Whether «Назад» has somewhere to go.
  bool get _goesBack => widget.onBack != null || _steps.indexOf(_step!) > 0;

  /// A card of [FirstRunStep.start] chooses the path and moves to the next step
  /// in one action.
  Future<String?> _choose({required bool own}) async {
    setState(() => _own = own);
    // For the open database, the organization wizard asks everything else.
    if (own && !_newBase) {
      _used = true;
      context.go(AppRoutes.setup);
      return null;
    }
    return _next();
  }

  // --- the checks -----------------------------------------------------------

  Future<bool> _checkAdmin() async {
    final password = _text(_adminModel, _adminPassword);
    if (_admin == _AdminTask.first) {
      return _refuse(
        FirstRunStep.admin,
        _adminModel,
        newPasswordMessages(
          password,
          missing: 'Придумайте пароль адміністратора програми',
          field: _adminPassword.name,
          repeat: _text(_adminModel, _adminRepeat),
          repeatField: _adminRepeat.name,
        ),
      );
    }
    final refusal = password.isEmpty
        ? 'Введіть пароль адміністратора програми'
        : await serverPasswordRefusal(ref.read(authApiProvider), password);
    if (!mounted) return false;
    if (!_refuse(FirstRunStep.admin, _adminModel, [
      if (refusal != null)
        FieldMessage(field: _adminPassword.name, message: refusal),
    ])) {
      return false;
    }
    // The set of steps stays the same: it was settled at the start.
    _moved = true;
    ref.read(serverAdminProvider.notifier).enter(password);
    return true;
  }

  List<DemoTemplate> get _templates =>
      ref.read(demoTemplatesProvider).value ?? const [];

  DemoTemplate? get _chosen =>
      _templates.where((t) => t.code == _template).firstOrNull;

  /// The names of the databases on this computer, none of which a new database
  /// may take (including an older database the program can no longer open).
  List<String> get _takenNames =>
      baseNames(ref.read(basesRegistryProvider).value);

  /// The chosen company is made in full (several years), not as the story of
  /// one year.
  bool get _full =>
      _newBase &&
      DemoTemplatePicker.effectiveVolume(_chosen, _volume) == DemoVolume.full;

  bool _checkDemo() {
    final t = _chosen;
    if (t == null || !t.available) {
      throw const UserError('Виберіть готову компанію');
    }
    if (_year == null && !_full) {
      throw const UserError('Виберіть рік демо-даних');
    }
    return !_newBase || _demoName(t) != null;
  }

  /// The database name for [t]: the typed one or, if the field is empty, the
  /// one the template offers; `null` if it is rejected, with the error under
  /// the field.
  String? _demoName(DemoTemplate t) => _checkedName(
    FirstRunStep.demo,
    _baseNameModel,
    _baseName,
    suggested: demoBaseName(t, _takenNames),
  );

  bool _checkCompany() {
    if (_text(_companyModel, _company).trim().isEmpty) {
      return _refuse(FirstRunStep.own, _companyModel, [
        FieldMessage(
          field: _company.name,
          message: 'Напишіть, як називається ваша компанія',
        ),
      ]);
    }
    return _companyName() != null;
  }

  String? _companyName() =>
      _checkedName(FirstRunStep.own, _companyModel, _company);

  String? _checkedName(
    FirstRunStep step,
    FormModel model,
    FieldMeta field, {
    String? suggested,
  }) {
    try {
      final name = checkBaseName(
        _text(model, field),
        taken: _takenNames,
        suggested: suggested,
      );
      model.errors = null;
      return name;
    } on RpcException catch (e) {
      _refuseName(step, serverBaseNameError(e) ?? e.message);
      return null;
    }
  }

  void _refuseName(FirstRunStep step, String message) {
    final demo = step == FirstRunStep.demo;
    // A ready-made company's «Назва бази» is under «Більше налаштувань».
    if (demo) _more = true;
    _refuse(step, demo ? _baseNameModel : _companyModel, [
      FieldMessage(
        field: demo ? _baseName.name : _company.name,
        message: message,
      ),
    ]);
  }

  bool _checkUser() {
    final name = _text(_userModel, _userName).trim();
    return _refuse(FirstRunStep.user, _userModel, [
      if (name.isEmpty)
        FieldMessage(field: _userName.name, message: 'Напишіть своє ім\'я'),
      ...newPasswordMessages(
        _text(_userModel, _userPassword),
        missing: 'Придумайте пароль: вхід — лише з паролем',
      ),
    ]);
  }

  // --- the database
  // -------------------------------------------------------------

  void _stage(int current) {
    final now = _making;
    if (!mounted || now == null) return;
    setState(
      () => _making = (stages: now.stages, current: current, note: now.note),
    );
  }

  /// The last «Далі»: sets the administrator password, creates the database and
  /// signs in, showing the current stage on screen. A rejection goes back to
  /// the step and the field it is about.
  Future<String?> _create() async {
    // A step that was gone back to and changed is checked again, so nothing is
    // created from a wrong answer (the keyboard may leave a field without
    // «Далі»).
    final t = _own ? null : _chosen;
    if (!_own && !_checkDemo()) return null;
    if (!_newBase) return _fillCurrent(t!);
    final name = _own ? _companyName() : _demoName(t!);
    if (name == null) return null;
    final String? serverPassword;
    if (_admin == _AdminTask.none) {
      // The password has been held since «Керування базами» (`''` on a server
      // without an administrator); if it has been rejected in the meantime, it
      // is asked for again.
      serverPassword = await serverPasswordFor(
        context,
        ref,
        action: 'Створити базу',
      );
      if (serverPassword == null || !mounted) return null;
    } else {
      serverPassword = _text(_adminModel, _adminPassword);
    }
    final saves = _admin == _AdminTask.first && _adminSaved != serverPassword;
    setState(() {
      _failure = null;
      _making = (
        stages: [
          if (saves) 'Зберігаємо пароль адміністратора програми',
          'Створюємо базу «$name»',
          'Входимо в базу',
        ],
        current: 0,
        note: t == null
            ? 'Зазвичай це кілька секунд.'
            : _full
            ? 'Це може тривати до хвилини. Решту місяців програма дозаповнить, '
                  'коли ви вже працюватимете.'
            : _yearNote,
      );
    });
    var made = false;
    try {
      if (saves) {
        final saved = await _saveAdminPassword(serverPassword);
        if (!saved || !mounted) return null;
      }
      _stage(saves ? 1 : 0);
      final base = await _createBase(name, t, serverPassword);
      if (base == null || !mounted) return null;
      _used = true;
      made = true;
      _stage(saves ? 2 : 1);
      try {
        return await _enter(base, name, t);
      } on RpcException {
        // The database is there: its login, not a second try to make it.
        if (mounted) context.go(AppRoutes.loginPage(base: base.id));
        rethrow;
      }
    } on RpcException catch (e) {
      if (made || !mounted) rethrow;
      _fail(e);
      return null;
    } finally {
      // Once the database is created, this screen stays until the program
      // replaces it. A step shown again under the opening page would give the
      // keyboard to its field, and the field and the page would take it from
      // each other forever.
      if (!made && mounted && _making != null) {
        setState(() => _making = null);
        _focusStep();
      }
    }
  }

  static const _yearNote =
      'Рік операцій заповнюється цілком: це може тривати до хвилини.';

  /// Calls `server.adminPassword.set` for the first password; one typed anew
  /// after the database was rejected changes the first one. Returns `false` if
  /// rejected, and the administrator step says why.
  Future<bool> _saveAdminPassword(String password) async {
    // A password set on the server is the session's, even if the wizard has
    // gone meanwhile: the controllers are read before the gap.
    final admin = ref.read(serverAdminProvider.notifier);
    final auth = ref.read(authProvider.notifier);
    try {
      await ref
          .read(authApiProvider)
          .setServerPassword(password: password, serverPassword: _adminSaved);
    } on RpcException catch (e) {
      final message = ValidationErrors.of(e).fieldMessage('password');
      final taken = isServerPasswordRefusal(e);
      if (message == null && !taken) rethrow;
      if (!mounted) return false;
      // Somebody else on this computer set it in the meantime, so it is now
      // asked for.
      if (taken) _admin = _AdminTask.enter;
      _refuse(FirstRunStep.admin, _adminModel, [
        FieldMessage(field: _adminPassword.name, message: message ?? e.message),
      ]);
      return false;
    }
    _adminSaved = password;
    admin.enter(password);
    await auth.refreshStatus();
    return mounted;
  }

  /// `infobase.create`; `null`: refused, the step the refusal is about is shown
  /// again.
  Future<CreatedBase?> _createBase(
    String name,
    DemoTemplate? t,
    String serverPassword,
  ) async {
    final api = ref.read(basesApiProvider);
    final admin = ref.read(serverAdminProvider.notifier);
    final full = t != null && _full;
    try {
      return await api.createBase(
        name: name,
        template: t?.code ?? 'empty',
        year: t == null || full ? null : _year,
        volume: full ? DemoVolume.full : null,
        firstUser: _asksUser
            ? FirstUserInput(
                name: _text(_userModel, _userName).trim(),
                position: ref.read(authProvider).user?.position,
                password: _text(_userModel, _userPassword),
              )
            : creatorAsFirstUser(ref),
        serverPassword: serverPassword.isEmpty ? null : serverPassword,
      );
    } on RpcException catch (e) {
      if (isServerPasswordRefusal(e)) admin.leave();
      if (!mounted) return null;
      final errors = ValidationErrors.of(e);
      final user = [
        for (final f in [_userName, _userPassword])
          if (errors.fieldMessage('firstUser.${f.name}') case final m?)
            FieldMessage(field: f.name, message: m),
      ];
      if (isServerPasswordRefusal(e)) {
        if (_admin == _AdminTask.none) rethrow;
        // The password was changed in the meantime, so it is now asked for.
        _admin = _AdminTask.enter;
        _refuse(FirstRunStep.admin, _adminModel, [
          FieldMessage(field: _adminPassword.name, message: e.message),
        ]);
      } else if (serverBaseNameError(e) case final message?) {
        // Another client took the name meanwhile.
        _refuseName(t == null ? FirstRunStep.own : FirstRunStep.demo, message);
        ref.invalidate(basesRegistryProvider);
      } else if (user.isNotEmpty && _asksUser) {
        _refuse(FirstRunStep.user, _userModel, user);
      } else {
        rethrow;
      }
      return null;
    }
  }

  /// Opens the new database in this client and shows where work begins: the
  /// home page for a ready-made company, «Нова організація» for one's own. With
  /// an older server that gives no session for the first user, shows its login
  /// form.
  Future<String?> _enter(CreatedBase base, String name, DemoTemplate? t) async {
    final api = ref.read(basesApiProvider);
    final start = ref.read(setupStartProvider.notifier);
    final signedIn = await openBase(ref, base.id, session: base.session);
    if (!mounted) return null;
    if (!signedIn) {
      context.go(AppRoutes.loginPage(base: base.id));
      return null;
    }
    reloadClientState(ref);
    if (t == null) {
      start.offer(name);
      // Not the period of the base opened before.
      await applyWorkingPeriod(ref, currentMonthPeriod(ref));
      if (mounted) context.go(AppRoutes.setup);
      return null;
    }
    if (!_full) {
      final year = _year!;
      await applyWorkingPeriod(ref, t.workingPeriodFor(year));
      if (mounted) context.go(AppRoutes.dashboard);
      return 'Базу «$name» за $year рік створено';
    }
    final seeding = base.seeding;
    if (seeding == null || seeding.complete) {
      await applyWorkingPeriod(
        ref,
        seeding?.lastMonth ?? t.volume?.workingPeriod,
      );
      if (mounted) context.go(AppRoutes.dashboard);
      return 'Базу «$name» створено й заповнено';
    }
    // The months are filled in the background under the session of the new
    // database: the loop outlives this screen, the shell strip shows the
    // progress, and the accountant works in the database meanwhile. The period
    // is set first, then the filling starts (`DemoFillController.run`).
    final fill = ref.read(demoFillProvider.notifier);
    await applyWorkingPeriod(ref, seeding.lastMonth);
    unawaited(fill.run(api, id: base.id, name: name, first: seeding));
    if (!mounted) return null;
    // Shown before the screen closes; otherwise the message would disappear
    // with it.
    showInfoSnack(
      context,
      'Базу «$name» створено. Демо-дані заповнюються у фоні: хід видно '
      'у смузі вгорі вікна, працювати в базі можна вже зараз',
    );
    context.go(AppRoutes.dashboard);
    return null;
  }

  /// The open database without an organization: a year of the ready company.
  Future<String?> _fillCurrent(DemoTemplate t) async {
    final year = _year!;
    setState(() {
      _failure = null;
      _making = (
        stages: ['Заповнюємо базу: ${t.label}'],
        current: 0,
        note: _yearNote,
      );
    });
    try {
      await ref.read(basesApiProvider).demoSeed(template: t.code, year: year);
    } on RpcException catch (e) {
      if (!mounted) rethrow;
      _fail(e);
      return null;
    }
    if (!mounted) return null;
    // The filling screen stays until the database page replaces it (see
    // [_create]).
    _used = true;
    reloadClientState(ref);
    await applyWorkingPeriod(ref, t.workingPeriodFor(year));
    if (!mounted) return null;
    context.go(AppRoutes.dashboard);
    return 'Базу заповнено: ${t.label}, $year рік';
  }

  // --- the screen -----------------------------------------------------------

  bool get _dirty =>
      !_used &&
      (_adminModel.changed ||
          _companyModel.changed ||
          _baseNameModel.changed ||
          _userModel.changed);

  static const _leaveTitle = 'Закрити створення бази?';
  static const _leaveMessage =
      'Базу ще не створено. Якщо закрити, введене доведеться набрати знову.';

  void _run(String id) => unawaited(_host.currentState?.run(id));

  /// The main button of the step.
  void _runMain() => _run(_step == _steps.last ? 'create' : 'next');

  @override
  Widget build(BuildContext context) {
    if (_resuming) return const LoadingIndicator();
    final status = ref.watch(serverAdminStatusProvider);
    final templates = ref.watch(demoTemplatesProvider);
    ref.listen(demoTemplatesProvider, (before, now) {
      // The companies arrived after the step that asks for them was shown.
      if (now.hasValue &&
          before?.hasValue != true &&
          _step == FirstRunStep.demo) {
        _focusStep();
      }
    });
    // The registry: the names a new database must not take.
    ref.watch(basesRegistryProvider);
    _settle(status);
    if (templates.value case final list? when _chosen == null) {
      final first = list.where((t) => t.available).firstOrNull;
      _template = first?.code;
      _year = first?.initialYear;
    }
    // Creating a database is an action of the program administrator: without
    // the password nobody here can create one (`serve --data-dir` before the
    // operator has set it).
    final closed = ref.watch(serverActionRefusalProvider);
    final refusal = _newBase ? closed : null;
    final step = _step!;
    final steps = _steps;
    final making = _making != null;
    final last = step == steps.last;
    final waits = step == FirstRunStep.demo && _chosen == null;
    // No ready-made company can be created, for one shared reason, so the only
    // way is back.
    final noCompany = waits
        ? DemoTemplatePicker.commonRefusal(templates.value ?? const [])
        : null;
    // Leaving the wizard asks for confirmation before the passwords and names
    // are lost.
    return UnsavedGuard(
      dirty: () => _dirty,
      changes: Listenable.merge([
        _adminModel,
        _companyModel,
        _baseNameModel,
        _userModel,
      ]),
      save: null,
      discard: () {},
      title: _leaveTitle,
      message: _leaveMessage,
      child: ActionHost(
        key: _host,
        actions: [
          if (step == FirstRunStep.start) ...[
            AppAction(
              id: 'startDemo',
              label: 'Спробувати на готовій компанії',
              enabled: refusal == null,
              disabledReason: refusal,
              run: () => _choose(own: false),
            ),
            AppAction(
              id: 'startOwn',
              label: 'Почати облік своєї компанії',
              enabled: refusal == null,
              disabledReason: refusal,
              run: () => _choose(own: true),
            ),
          ] else
            AppAction(
              id: last ? 'create' : 'next',
              label: !last
                  ? 'Далі'
                  : _newBase
                  ? 'Створити базу і ввійти'
                  : 'Заповнити базу',
              shortcut: const SingleActivator(LogicalKeyboardKey.enter),
              primary: true,
              enabled: !waits && !making,
              disabledReason: noCompany,
              run: _next,
            ),
          if (_goesBack)
            AppAction(
              id: 'back',
              label: 'Назад',
              shortcut: AppCommands.back,
              enabled: !making,
              run: _back,
            ),
        ],
        // The step keys also work from a field, where the plain keys of the
        // actions belong to the field: Esc and Alt+← go back, Ctrl+Enter moves
        // on.
        child: CallbackShortcuts(
          bindings: {
            if (_goesBack) ...{
              AppCommands.back: () => _run('back'),
              AppCommands.backAlt: () => _run('back'),
            },
            if (step != FirstRunStep.start) AppCommands.submit: _runMain,
          },
          child: TabOrder.fieldsFirst(
            FirstRunFrame(
              key: Key('first-run-step-${making ? 'making' : step.name}'),
              name: widget.name,
              step: steps.indexOf(step) + 1,
              steps: refusal == null ? steps.length : 0,
              actions: widget.frameActions,
              title: making
                  ? 'Готуємо вашу базу'
                  : refusal != null
                  ? 'Базу звідси ще не створити'
                  : _title(step),
              icon: making
                  ? Icons.hourglass_empty
                  : refusal != null
                  ? Icons.key_off_outlined
                  : _icon(step),
              lead: making || refusal != null ? null : _lead(step),
              foot: making || (step == FirstRunStep.start && !_goesBack)
                  ? null
                  : _Foot(
                      focus: _footFocus,
                      back: _goesBack,
                      main: step == FirstRunStep.start || noCompany != null
                          ? null
                          : last
                          ? 'create'
                          : 'next',
                    ),
              child: switch (_making) {
                final now? => FirstRunMaking(
                  stages: now.stages,
                  current: now.current,
                  note: now.note,
                ),
                null => _withFailure(_body(context, step, templates, refusal)),
              },
            ),
          ),
        ),
      ),
    );
  }

  /// The step body, with the reason why the database was not created above it.
  Widget _withFailure(Widget body) {
    final error = _failure;
    if (error == null) return body;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Semantics(
          liveRegion: true,
          child: NoticeBanner(
            key: const Key('first-run-failure'),
            tone: StatusTone.error,
            strong: _newBase ? 'Базу не створено.' : 'Базу не заповнено.',
            text: [
              'Введене збережено: спробуйте ще раз.',
              if (!_own)
                'Якщо не допоможе, поверніться й оберіть іншу компанію.',
              if (widget.reports)
                'Повідомити нас про помилку — значок угорі праворуч.',
            ].join(' '),
            details: [
              'Причина: ${describeError(error)}',
              ...errorDetailsOf(error),
            ],
            diagnostics: errorDiagnosticsText(error),
          ),
        ),
        const SizedBox(height: DsSpace.xl),
        body,
      ],
    );
  }

  String _title(FirstRunStep step) => switch (step) {
    FirstRunStep.admin => 'Пароль адміністратора програми',
    FirstRunStep.start => 'З чого почнемо?',
    FirstRunStep.demo => 'Яка компанія ближча до вашої?',
    FirstRunStep.own => 'Як називається компанія чи ФОП?',
    FirstRunStep.user => 'Хто працюватиме в базі?',
  };

  IconData _icon(FirstRunStep step) => switch (step) {
    FirstRunStep.admin => Icons.key_outlined,
    FirstRunStep.start => Icons.flag_outlined,
    FirstRunStep.demo => Icons.storefront_outlined,
    FirstRunStep.own => Icons.add_business_outlined,
    FirstRunStep.user => Icons.person_outline,
  };

  String _lead(FirstRunStep step) => switch (step) {
    FirstRunStep.admin =>
      _admin == _AdminTask.first
          ? 'Адміністратор програми — це ви: той, хто поставив її на цей '
                'комп\'ютер. Пароль потрібен зрідка — щоб створити чи '
                'видалити базу. Для щоденної роботи наприкінці задасте '
                'інший.'
          : 'Нову базу створює адміністратор програми. Введіть пароль, який '
                'задали під час першого запуску.',
    FirstRunStep.start =>
      _newBase
          ? 'Натисніть, з чого почати. Друге додасте потім: баз може бути '
                'кілька, вони не змішуються.'
          : 'У цій базі ще немає компанії.',
    FirstRunStep.demo =>
      'Компанії вигадані, облік у них уже ведеться. Пробуйте що завгодно: '
          'справжніх даних тут немає.',
    FirstRunStep.own =>
      'Коротко, як вам зручно: так зватиметься й база. Повну назву для '
          'документів, реквізити, податки й залишки програма спитає після '
          'входу.',
    FirstRunStep.user =>
      'Почніть із себе: ваше ім\'я програма показуватиме в журналі змін. '
          'Інших людей додасте потім.',
  };

  Widget _body(
    BuildContext context,
    FirstRunStep step,
    AsyncValue<List<DemoTemplate>> templates,
    String? refusal,
  ) => switch (step) {
    FirstRunStep.admin => _adminBody(context),
    FirstRunStep.start => _startBody(context, refusal),
    FirstRunStep.demo => templates.when(
      loading: () => const LoadingIndicator(),
      error: (e, _) => ErrorPanel(
        error: e,
        onRetry: () => ref.invalidate(demoTemplatesProvider),
      ),
      data: (list) => _demoBody(context, list),
    ),
    FirstRunStep.own => FirstRunFields(
      model: _companyModel,
      fields: const [_company],
      formOf: _formOf,
      onSubmit: _runMain,
    ),
    FirstRunStep.user => _userBody(context),
  };

  Widget _adminBody(BuildContext context) {
    final first = _admin == _AdminTask.first;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        FirstRunFields(
          model: _adminModel,
          fields: first
              ? const [_adminPassword, _adminRepeat]
              : const [_adminEnter],
          formOf: _formOf,
          onSubmit: _runMain,
        ),
        const SizedBox(height: DsSpace.xl),
        NoticeBanner(
          key: const Key('first-run-admin-note'),
          tone: StatusTone.info,
          icon: first ? Icons.edit_note : Icons.help_outline,
          text: first
              ? 'Запишіть цей пароль: нагадати його програма не зможе. '
                    'Без нього не створити й не видалити базу; працювати у '
                    'створених можна й далі.'
              : ref.watch(_onOwnComputer)
              ? 'Забули пароль? Новий задають на комп\'ютері, де стоїть '
                    'програма. Як саме — $forgottenPasswordPlace.'
              : 'Забули пароль? Новий задає команда «ledgerd server '
                    'set-admin-password» на комп\'ютері, де працює програма.',
        ),
      ],
    );
  }

  Widget _startBody(BuildContext context, String? refusal) {
    // Neither path is available, so only the reason is shown, not two cards
    // that do nothing.
    if (refusal != null) {
      return NoticeBanner(
        key: const Key('first-run-refusal'),
        tone: StatusTone.warning,
        text: refusal,
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ActionTarget(
          ids: const {'startDemo', 'startOwn'},
          child: ArrowFocus(
            order: ArrowFocusOrder.reading,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: DsSpace.xl,
              children: [
                FirstRunPathCard(
                  key: const Key('first-run-demo'),
                  semanticsId: 'action:startDemo',
                  icon: Icons.school_outlined,
                  purpose: 'Для знайомства',
                  title: 'Спробувати на готовій компанії',
                  text:
                      'Вигадана компанія, у якій уже є документи, проводки, '
                      'закриті місяці й звіти.',
                  focusNode: _demoCardFocus,
                  onPressed: () => _run('startDemo'),
                ),
                FirstRunPathCard(
                  key: const Key('first-run-own'),
                  semanticsId: 'action:startOwn',
                  icon: Icons.add_business_outlined,
                  purpose: 'Для роботи',
                  title: 'Почати облік своєї компанії',
                  text:
                      'Порожня база для ТОВ чи ФОП — вашого або вашого '
                      'клієнта. Програма проведе вас через реквізити, податки '
                      'й залишки.',
                  focusNode: _ownCardFocus,
                  onPressed: () => _run('startOwn'),
                ),
              ],
            ),
          ),
        ),
        if (widget.dataDir case final dir?) ...[
          const SizedBox(height: DsSpace.xl),
          Text(
            'Усі дані лишаються на цьому комп\'ютері: $dir',
            key: const Key('first-run-data-dir'),
            style: DsText.captionMuted(context),
          ),
        ],
        const SizedBox(height: DsSpace.sm),
        // The help opens before the login: who only looks reads it first.
        TabOrder.afterFields(
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: withSemanticsId(
              'action:firstRunHelp',
              TextButton.icon(
                key: const Key('first-run-help'),
                onPressed: () => context.go(AppRoutes.helpRoot),
                icon: const Icon(Icons.help_outline),
                label: const Text('Що вміє програма'),
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _demoBody(BuildContext context, List<DemoTemplate> templates) {
    // Shows only the reason, not the same words on five cards that do nothing.
    if (DemoTemplatePicker.commonRefusal(templates) case final refusal?) {
      return NoticeBanner(
        key: const Key('first-run-refusal'),
        tone: StatusTone.warning,
        text: refusal,
      );
    }
    final chosen = _chosen;
    final name = chosen == null ? null : demoBaseName(chosen, _takenNames);
    final typedName = _text(_baseNameModel, _baseName).trim();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        FirstRunCompanies(
          templates: templates,
          chosen: _template,
          focusOf: _focusOfCompany,
          onSubmit: _runMain,
          onChanged: (t) => setState(() {
            _template = t.code;
            _year = t.initialYear;
          }),
        ),
        const SizedBox(height: DsSpace.md),
        TabOrder.afterFields(
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: withSemanticsId(
              'action:firstRunMore',
              TextButton.icon(
                key: const Key('first-run-more'),
                icon: Icon(_more ? Icons.expand_less : Icons.expand_more),
                label: Text(
                  _newBase
                      ? 'Більше налаштувань: обсяг даних, назва бази'
                      : 'Більше налаштувань: рік',
                ),
                onPressed: () {
                  setState(() => _more = !_more);
                  if (_more) _showMore();
                },
              ),
            ),
          ),
        ),
        // What is taken unless changed: closed settings hide no surprise.
        if (!_more && chosen != null)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: DsSpace.lg),
            child: Text(
              [
                if (_full)
                  'Повний приклад: ${_lowerFirst(chosen.volume?.label ?? '')}'
                else
                  'Рік прикладу: ${_year ?? ''}',
                if (_newBase) 'База: «${typedName.isEmpty ? name : typedName}»',
              ].join('. '),
              key: const Key('first-run-more-summary'),
              style: DsText.captionMuted(context),
            ),
          ),
        if (_more) ...[
          const SizedBox(height: DsSpace.md),
          KeyedSubtree(
            key: _moreKey,
            child: Focus(
              focusNode: _moreFocus,
              child: Padding(
                padding: const EdgeInsets.only(bottom: DsSpace.lg),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    DemoDataOptions(
                      template: chosen,
                      year: _year,
                      // A new database offers «Обсяг даних»; the demo year in
                      // the open database is still the one-year story.
                      volume: _newBase ? _volume : null,
                      onVolumeChanged: (v) {
                        setState(() => _volume = v);
                        // «Короткий приклад» adds the year above the name
                        _showMore(focus: false);
                      },
                      onYearChanged: (y) => setState(() => _year = y),
                    ),
                    if (_newBase) ...[
                      const SizedBox(height: DsSpace.xl),
                      FirstRunFields(
                        model: _baseNameModel,
                        fields: [_baseNameWithHint(name)],
                        formOf: _formOf,
                        onSubmit: _runMain,
                      ),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ],
      ],
    );
  }

  static String _lowerFirst(String s) =>
      s.isEmpty ? s : s[0].toLowerCase() + s.substring(1);

  /// «Більше налаштувань» opened (or grown) under the edge of the card:
  /// brought into view, with the keyboard in the first of them ([focus]).
  void _showMore({bool focus = true}) =>
      WidgetsBinding.instance.addPostFrameCallback((_) {
        final more = _moreKey.currentContext;
        if (!mounted || more == null) return;
        if (focus) firstTraversalNode(_moreFocus)?.requestFocus();
        unawaited(
          Scrollable.ensureVisible(
            more,
            duration: DsMotion.of(context, DsDuration.scroll),
            curve: DsMotion.standard,
            alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
          ),
        );
      });

  Widget _userBody(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      // Typed once and shown, so a slip is seen immediately and there is no
      // second field to repeat it in; the field's eye button hides it.
      RevealedPasswords(
        child: FirstRunFields(
          model: _userModel,
          fields: const [_userName, _userPassword],
          formOf: _formOf,
          onSubmit: _runMain,
        ),
      ),
      const SizedBox(height: DsSpace.xl),
      Text(
        [
          'Це ваш щоденний пароль: з ним ви входитимете в цю базу. Він '
              'видний, щоб не помилитися, — око праворуч його ховає.',
          if (_hasBases)
            'У кожної бази паролі свої; узяти той самий, що в іншій, можна.',
          if (ref.watch(_onOwnComputer))
            'Забудете — дані не зникнуть. Як задати новий — '
                '$forgottenPasswordPlace.',
        ].join(' '),
        key: const Key('first-run-user-note'),
        style: DsText.muted(context),
      ),
    ],
  );
}

/// A step's buttons: «Назад» at the start and the main one at the end, always
/// in the same places. Tab reaches the main one first.
class _Foot extends StatelessWidget {
  const _Foot({required this.back, required this.main, required this.focus});

  final bool back;

  /// The id of the main action; `null`: the cards of the step are its buttons.
  final String? main;

  /// The focus node of the button that leads on: the main one or, without it,
  /// «Назад». The keyboard goes to it when the step asks nothing (after a
  /// failure, or with no company to choose).
  final FocusNode focus;

  @override
  Widget build(BuildContext context) => TabOrder.group(
    Row(
      children: [
        if (back)
          TabOrder.part(
            2,
            main == null
                ? Focus(
                    focusNode: focus,
                    child: const ActionButtons(only: ['back']),
                  )
                : const ActionButtons(only: ['back']),
          ),
        // Drawn only if an action of the step has no button of its own.
        const ActionMoreButton(),
        Expanded(
          child: switch (main) {
            final id? => Align(
              alignment: AlignmentDirectional.centerEnd,
              child: TabOrder.part(
                1,
                Focus(
                  focusNode: focus,
                  child: ActionButtons(only: [id]),
                ),
              ),
            ),
            null => const SizedBox.shrink(),
          },
        ),
      ],
    ),
  );
}
