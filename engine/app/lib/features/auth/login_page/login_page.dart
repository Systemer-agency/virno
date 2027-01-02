import '../../../core/ui/tab_order.dart';

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/community_links.dart';
import '../../../core/providers.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/typed_ahead.dart';
import '../../../core/ui/url_opener.dart';
import '../../../core/validation/form_validation.dart';
import '../../../core/validation/validation_errors.dart';
import '../../../shell/routes.dart';
import '../../bases/base_session.dart';
import '../../bases/bases_api.dart';
import '../../bases/bases_manager/bases_manager.dart';
import '../../bases/first_run_wizard/first_run_wizard.dart';
import '../../bug_report/bug_report_scope.dart';
import '../auth_api.dart';
import '../auth_controller.dart';
import '../entry_page/entry_page.dart';
import '../first_user_form.dart';
import '../login_by_name/login_by_name.dart';
import '../login_fields.dart';
import '../new_password.dart';
import '../server_admin.dart';

/// What the user chosen in «Хто ви?» does.
enum _Mode {
  /// Enters his password.
  password,

  /// Has none and sets it here («Задайте пароль, щоб увійти»): this computer
  /// in `ledgerd app` only.
  setFirst,

  /// Has entered the password the administrator gave and now sets their own
  /// (`PASSWORD_CHANGE_REQUIRED`).
  change,

  /// Has no password, and on a network server the database administrator sets
  /// it: an explanation replaces the fields.
  adminSets,
}

/// The explanation for a user without a password on a network server
/// (`auth.user.list {canSetFirstPassword: false}`, 1007 `ADMIN_SETS_PASSWORD`).
const adminSetsPasswordText =
    'У вас ще немає пароля. Пароль цій людині задає адміністратор бази: '
    'попросіть його задати вам пароль в «Адміністрування → Користувачі», '
    'потім увійдіть з ним.';

/// The hint on the login screen of a demo database: its demo users sign in with
/// this password (`engine::demo::DEMO_PASSWORD`); whoever created the database
/// signs in with their own.
const demoPasswordHint =
    'Ваш пароль у цій базі — той, що ви задали. У вигаданих людей '
    'демо-бази пароль — demo.';

/// A database's users for the login screen (`auth.user.list`).
final loginUsersProvider = FutureProvider.autoDispose.family<AuthUsers, String>(
  (ref, baseId) => ref.watch(authApiProvider).users(baseId),
);

/// After a login: drops the caches of the previous database and starts the
/// shell from [from] (`reloadClientState` after a login into another database).
void finishLogin(BuildContext context, WidgetRef ref, String? from) {
  reloadClientState(ref);
  context.go(_startOf(from));
}

/// The page the shell starts from after a login that was asked for on [from].
String _startOf(String? from) =>
    from == null || from.isEmpty || from.startsWith('/login')
    ? AppRoutes.dashboard
    : from;

/// What the login screen shows.
enum _View {
  /// A database's login form.
  login,

  /// «Керування базами»: the server's list of databases and what is done with
  /// them ([BasesManager]).
  bases,

  /// «Створити базу…»: the steps of the first start ([FirstRunWizard]).
  newBase,
}

/// «Вхід»: the database, «Хто ви?» (the database's users) and the password of a
/// user who has one. ↑/↓ choose, Enter signs in. A database without users shows
/// «Перший користувач»; an empty registry shows the steps of the first start
/// ([FirstRunWizard]).
///
/// «Керування базами…» asks for the password of the program administrator once
/// and opens the list of databases on the same screen ([BasesManager]:
/// databases are managed here, because the program has no «Бази»): a database's
/// «Увійти» brings back that database's form, «Створити базу…» goes through the
/// same steps as the first start, and «Скинути…» and «Видалити…» ask for
/// nothing more.
class LoginPage extends ConsumerStatefulWidget {
  const LoginPage({
    super.key,
    this.baseId,
    this.baseName,
    this.from,
    this.bases = false,
  });

  /// The requested database (`?base=`).
  final String? baseId;

  /// `?name=`: the name of the database a link leads to
  /// ([AppRoutes.loginLink]), for the login by name.
  final String? baseName;

  /// Where to return after the login (`?from=`).
  final String? from;

  /// `?bases=1`: the screen opens on its list of databases («Вийти й обрати
  /// іншу базу»).
  final bool bases;

  @override
  ConsumerState<LoginPage> createState() => _LoginPageState();
}

class _LoginPageState extends ConsumerState<LoginPage> {
  String? _base;

  /// The name of [_base] in the list it was chosen in, for the login by name.
  String? _baseName;
  String? _user;
  final _host = GlobalKey<ActionHostState>();
  final _listFocus = FocusNode(debugLabel: 'login-users');

  /// «Хто ви?» with the password under it: what is typed right after a user is
  /// chosen goes into that user's password ([TypedIntoField.beginIn]).
  final _whoFocus = FocusNode(
    debugLabel: 'login-who',
    canRequestFocus: false,
    skipTraversal: true,
  );

  /// The password of the selected user (or the new one, for a user without a
  /// password): each user gets a new form.
  FormModel _password = FormModel(fields: loginPasswordFields(true));
  GlobalKey<FormBuilderState> _passwordForm = GlobalKey();

  /// The password the administrator gave, which the server accepted with
  /// `PASSWORD_CHANGE_REQUIRED`: the user now sets their own ([_Mode.change]).
  String? _changeFrom;

  /// Whether the server answered 1007 `ADMIN_SETS_PASSWORD` for the chosen
  /// user.
  bool _adminSets = false;

  /// Whether the chosen user's password was rejected; the screen then says
  /// where a forgotten one is reset ([passwordForgottenHint]).
  bool _wrongPassword = false;

  /// The row of the chosen user in «Хто ви?»: it is scrolled into view when the
  /// list scrolls (a user the client chose from the last login could be below
  /// the list's edge).
  final _chosenRow = GlobalKey(debugLabel: 'login-chosen-row');

  /// The user whose row was last brought into view.
  String? _shown;

  /// The login form, the list of databases or «Створити базу…». A new database
  /// is created without signing in (from the list, or from a database that
  /// cannot be opened: an older data format, a missing file), so the user is
  /// never locked out.
  late _View _view = widget.bases ? _View.bases : _View.login;

  /// Where «Назад» on the first step of «Створити базу…» leads.
  _View _newBaseFrom = _View.login;

  /// The first start began here (the registry was empty). The wizard then stays
  /// until it closes itself, although its database is already in the registry:
  /// signing in to it is the last step of the wizard.
  bool _firstStart = false;

  @override
  void didUpdateWidget(covariant LoginPage old) {
    super.didUpdateWidget(old);
    if (widget.bases && !old.bases) _view = _View.bases;
    // The wizard sent to the login form of its new database (an older server).
    if (widget.baseId != old.baseId) {
      _firstStart = false;
      if (_view == _View.newBase) _view = _View.login;
    }
  }

  void _show(_View view) {
    // Going back to the login form ends the work with the databases, so the
    // server administrator's password is not left for whoever comes to this
    // screen next («Створити базу…» keeps it because it asks for it).
    if (view == _View.login) ref.read(serverAdminProvider.notifier).leave();
    setState(() {
      if (view == _View.newBase) _newBaseFrom = _view;
      _firstStart = false;
      _view = view;
    });
  }

  /// The server lists neither its databases nor their users before the login:
  /// the form asks for their names ([LoginByName]).
  bool get _byName => ref.read(authProvider).status?.loginByName ?? false;

  /// «Керування базами…»: the password of the program administrator is asked
  /// for on entry, once for everything done with the databases; without it the
  /// login form stays. A server without the password (its operator sets it)
  /// opens the list, which says why nothing can be done there.
  Future<void> _manageBases() async {
    if (ref.read(serverAdminStatusProvider)?.passwordSet ?? false) {
      final password = await serverPasswordFor(
        context,
        ref,
        action: 'Керування базами',
      );
      if (password == null || !mounted) return;
    }
    _show(_View.bases);
  }

  @override
  void dispose() {
    _password.dispose();
    _listFocus.dispose();
    _whoFocus.dispose();
    super.dispose();
  }

  String? _baseOf(BaseRegistry? registry, AuthState auth) {
    final ids = registry?.bases.map((b) => b.id).toSet();
    for (final candidate in [
      // Uses the database chosen here, unless it was deleted meanwhile.
      _base,
      widget.baseId,
      auth.baseId,
      // Then the database this client remembers on this server; the server's
      // last database is only a fallback for a new client.
      ref.read(authProvider.notifier).lastBase,
      auth.status?.lastBase,
    ]) {
      if (candidate == null) continue;
      if (ids == null || ids.contains(candidate)) return candidate;
    }
    return registry?.bases.firstOrNull?.id;
  }

  /// Creates a new, empty password form (for another user or another database).
  void _clearPassword([bool hasPassword = true]) {
    _changeFrom = null;
    _adminSets = false;
    _wrongPassword = false;
    // The field of the old form keeps the keyboard until the next frame and
    // passes its text to its model when it loses it (a key typed into it
    // meanwhile goes there too), so the model is disposed after the frame.
    final old = _password;
    WidgetsBinding.instance.addPostFrameCallback((_) => old.dispose());
    _password = FormModel(fields: loginPasswordFields(hasPassword));
    _passwordForm = GlobalKey();
  }

  void _selectBase(String? id) {
    if (id == null || id == _base) return;
    setState(() {
      _base = id;
      _user = null;
      _clearPassword();
    });
  }

  UserInfo? _selected(AuthUsers users) {
    final list = users.users;
    if (list.isEmpty) return null;
    final last = ref.read(authProvider.notifier).lastUser(users.base.id);
    final id = _user ?? last;
    return list.where((u) => u.id == id).firstOrNull ?? list.first;
  }

  /// Selects [user] (a click, ↓ or ↑): creates a new password form for them,
  /// whose field takes the keyboard with the next frame. Keys typed immediately
  /// are not lost («жодна набрана цифра не губиться»). Until then the keyboard
  /// stays in the list: the next ↓, ↑ or Enter belongs to the list, not to the
  /// field going away, and characters, Backspace and Enter wait for the new
  /// field and go into it.
  void _select(UserInfo user) {
    _listFocus.requestFocus();
    TypedIntoField.beginIn(_whoFocus);
    setState(() {
      _user = user.id;
      _clearPassword(user.hasPassword);
    });
    // Moves the focus to the password of a user who has one, or to the new
    // password of a user who has none.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _focusPassword();
    });
  }

  /// Scrolls the row of user [id] into view once they are chosen (the «Хто ви?»
  /// list scrolls when it is taller than its space).
  void _showChosen(String id) {
    if (_shown == id) return;
    _shown = id;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final row = _chosenRow.currentContext;
      if (!mounted || row == null) return;
      unawaited(
        Scrollable.ensureVisible(
          row,
          alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
        ),
      );
    });
  }

  /// Moves the focus to the password of the chosen user; without the fields
  /// (the administrator sets it), to the list, where ↑/↓ choose another.
  void _focusPassword() {
    final form = _passwordForm.currentState;
    if (form == null) {
      _listFocus.requestFocus();
    } else {
      form.focusField(loginPasswordField.name);
    }
  }

  _Mode _modeOf(UserInfo user, AuthUsers users) {
    if (user.hasPassword) {
      return _changeFrom == null ? _Mode.password : _Mode.change;
    }
    return users.canSetFirstPassword && !_adminSets
        ? _Mode.setFirst
        : _Mode.adminSets;
  }

  /// The password was right, and the administrator asked the user to set their
  /// own: shows the new password and its repeat instead of the password.
  void _toChange(String given) {
    setState(() {
      _clearPassword(false);
      _changeFrom = given;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _passwordForm.currentState?.focusField(newPasswordField.name);
    });
  }

  /// The password the administrator gave turned out wrong (changed
  /// meanwhile): back to the password, the message under it.
  void _backToPassword(String message) {
    setState(() => _clearPassword(true));
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _refuseWith([
        FieldMessage(field: loginPasswordField.name, message: message),
      ]);
    });
  }

  void _move(AuthUsers users, int delta) {
    final list = users.users;
    final current = _selected(users);
    if (current == null) return;
    final i = (list.indexOf(current) + delta).clamp(0, list.length - 1);
    _select(list[i]);
  }

  /// Shows the messages under the password fields and focuses the first field
  /// with one: once the form shows them, it looks for the first among its own.
  /// The rejected password is selected there, so what is typed next replaces
  /// it.
  void _refuse(ValidationErrors errors) {
    _password.errors = errors;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _passwordForm.currentState?.focusFirstError();
    });
  }

  void _refuseWith(List<FieldMessage> messages) =>
      _refuse(ValidationErrors.of(clientValidationError(messages)));

  /// «Увійти»: a wrong password stays under its field; any other error goes to
  /// the snack bar of the action. A user without a password sets one first
  /// («Задайте пароль, щоб увійти»: `auth.password.set` signs in).
  Future<String?> _login(String baseId, UserInfo user, _Mode mode) async {
    if (mode == _Mode.adminSets) return null;
    final password =
        _password.values[loginPasswordField.name]?.toString() ?? '';
    if (mode == _Mode.password && password.isEmpty) {
      _refuseWith(const [
        FieldMessage(field: 'password', message: 'Введіть пароль'),
      ]);
      return null;
    }
    final current = _changeFrom;
    if (mode != _Mode.password) {
      final repeat =
          _password.values[repeatPasswordField.name]?.toString() ?? '';
      final messages = [
        ...newPasswordMessages(
          password,
          missing: 'Введіть пароль',
          repeat: repeat,
        ),
        if (current != null && password.isNotEmpty && password == current)
          const FieldMessage(field: 'password', message: sameAsGivenText),
      ];
      if (messages.isNotEmpty) {
        _refuseWith(messages);
        return null;
      }
    }
    _password.errors = null;
    final auth = ref.read(authProvider.notifier);
    // Determines who last worked here in this window: the user who pressed
    // «Вийти», or the database's last user (a session that ended); `null` means
    // nobody.
    final previous = auth.leftBy ?? auth.lastUser(baseId);
    try {
      if (mode == _Mode.password) {
        await auth.login(baseId: baseId, userId: user.id, password: password);
      } else {
        await auth.setFirstPassword(
          baseId: baseId,
          userId: user.id,
          password: password,
          currentPassword: current,
        );
      }
    } on Object catch (e) {
      // The password the administrator gave is right, and the administrator
      // asked the user to set their own: the user does it here, before the
      // session.
      if (e is RpcException && e.kind == 'PASSWORD_CHANGE_REQUIRED') {
        if (mounted) _toChange(password);
        return null;
      }
      // On a network server the database administrator sets the first password,
      // not whoever picks the name first.
      if (refusalReason(e) == 'ADMIN_SETS_PASSWORD') {
        if (mounted) {
          setState(() => _adminSets = true);
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted) _listFocus.requestFocus();
          });
        }
        return null;
      }
      // Somebody set or removed the password meanwhile: the list shows the new
      // state, and the user's form follows.
      if (e is RpcException &&
          const {'PASSWORD_NOT_SET', 'PASSWORD_ALREADY_SET'}.contains(e.kind)) {
        if (mounted) {
          setState(() => _clearPassword(user.hasPassword));
          ref.invalidate(loginUsersProvider(baseId));
        }
        rethrow;
      }
      final errors = ValidationErrors.of(e);
      if (errors.fieldMessage('currentPassword') case final message?
          when current != null) {
        if (mounted) _backToPassword(message);
        return null;
      }
      if (errors.fieldMessage(loginPasswordField.name) == null) rethrow;
      if (mounted) {
        setState(() => _wrongPassword = mode == _Mode.password);
        _refuse(errors);
      }
      return null;
    }
    // The page the client was on belongs to the user who worked there. The same
    // user goes back to it (a session that ended), and another one goes to
    // their own Головна; otherwise, after «Вийти», the next user would get the
    // previous one's page, with a rejection they could not explain. A link to a
    // screen (`/open?t=…`) is one the user has just followed, not someone
    // else's page: it opens for whoever signs in, and the server checks it for
    // that user.
    if (mounted) {
      final same = previous == null || previous == user.id;
      finishLogin(context, ref, _returnTo(same: same));
    }
    return null;
  }

  /// Where the shell starts after the login (see above): [LoginPage.from] if
  /// the [same] person last worked in this window, or for a link, otherwise the
  /// user's Головна.
  String? _returnTo({required bool same}) {
    final link = widget.from?.startsWith('${AppRoutes.open}?') ?? false;
    return same || link ? widget.from : null;
  }

  /// The first user of a database without users: a server action, with the
  /// password of the server administrator, because otherwise the first one to
  /// reach the server would become the database's «Адміністратор».
  Future<void> _setup(String baseId, FirstUserValues v) async {
    // The first user is a new user: the page of the one who left is not theirs.
    final auth = ref.read(authProvider.notifier);
    final previous = auth.leftBy ?? auth.lastUser(baseId);
    final done = await withServerPassword(
      context,
      ref,
      action: 'Перший користувач бази',
      call: (serverPassword) async {
        await ref
            .read(authProvider.notifier)
            .setupFirstUser(
              baseId: baseId,
              name: v.name,
              position: v.position,
              password: v.password,
              serverPassword: serverPassword,
            );
        return true;
      },
    );
    if (done == true && mounted) {
      final user = ref.read(authProvider).user?.id;
      final same = previous == null || previous == user;
      finishLogin(context, ref, _returnTo(same: same));
    }
  }

  @override
  Widget build(BuildContext context) {
    if (entryPageInsteadOfLogin(ref) case final page?) return page;
    final auth = ref.watch(authProvider);
    final registry = ref.watch(basesRegistryProvider);
    // The page was opened at the address of the login (a bookmark, the history
    // of the browser) with a session that is still valid: nobody has to log in.
    // A link to another database asks for the login into that one.
    ref.listen(authProvider, (before, now) {
      if (before?.phase == AuthPhase.checking &&
          now.signedIn &&
          (widget.baseName ?? now.session?.base.name) ==
              now.session?.base.name) {
        context.go(_startOf(widget.from));
      }
    });
    // The server began to hide its databases after this client read its status
    // (the first database appeared on it): the status says to ask for names.
    ref.listen(basesRegistryProvider, (before, now) {
      if (before?.error != now.error &&
          refusalReason(now.error) == 'LOGIN_BY_NAME') {
        unawaited(ref.read(authProvider.notifier).refreshStatus());
      }
    });
    return Scaffold(
      body: registry.when(
        skipLoadingOnReload: true,
        loading: () => const LoadingIndicator(),
        error: (e, _) => refusalReason(e) == 'LOGIN_BY_NAME'
            ? const LoadingIndicator()
            : ErrorPanel(
                error: e,
                onRetry: () => ref.invalidate(basesRegistryProvider),
              ),
        data: (r) {
          if (r != null && r.bases.isEmpty) _firstStart = true;
          if ((r != null || _byName) &&
              (_firstStart || _view == _View.newBase)) {
            return _FirstRunSpace(
              child: FirstRunWizard(
                target: FirstRunTarget.newBase,
                dataDir: r?.dataDir,
                name: _firstStart ? null : 'Нова база',
                // Goes back to the list or the form it was opened from; an empty
                // registry has nothing to go back to.
                onBack: r != null && r.bases.isEmpty
                    ? null
                    : () => _show(_newBaseFrom),
                frameActions: const [_ReportButton()],
                reports: _reportsHere(ref),
              ),
            );
          }
          final base = _baseOf(r, auth);
          if (r != null && _view == _View.bases) {
            return _Frame(
              maxWidth: _Frame.wide,
              child: BasesManager(
                registry: r,
                selected: base,
                onChoose: (id) {
                  // On a database's «Увійти» (Enter, a double click), the
                  // database's form appears in a later frame, and a password
                  // typed immediately waits for it ([_select]).
                  TypedIntoField.beginIn(_whoFocus);
                  _baseName = r.byId(id)?.name;
                  _selectBase(id);
                  _show(_View.login);
                },
                onNewBase: () => _show(_View.newBase),
                onBack: () => _show(_View.login),
                // Reloads the users of a database that was reset or deleted.
                onChanged: (id) => ref.invalidate(loginUsersProvider(id)),
              ),
            );
          }
          if (_byName) {
            // A link names its database; the client knows the id (and with it
            // the user's name) only of one it has signed in to.
            final linked = _base == null ? widget.baseName : null;
            return _Frame(
              child: LoginByName(
                // Another database chosen in the list has its own names.
                key: ValueKey((_base, linked)),
                baseId: linked == null
                    ? base
                    : ref
                          .read(authProvider.notifier)
                          .recentBases
                          .where((b) => b.base == linked)
                          .firstOrNull
                          ?.id,
                baseName: _baseName ?? linked,
                otherBase: widget.bases && _base == null,
                onSignedIn: ({required same}) =>
                    finishLogin(context, ref, _returnTo(same: same)),
                onManageBases:
                    ref.watch(serverAdminStatusProvider)?.passwordSet ?? false
                    ? () => unawaited(_manageBases())
                    : null,
              ),
            );
          }
          return _Frame(
            child: base == null
                ? const Text(
                    'Сервер не назвав базу для входу. Запустіть програму '
                    'звичайним способом або вкажіть базу в адресі (?base=).',
                  )
                : _body(context, auth, r, base),
          );
        },
      ),
    );
  }

  Widget _body(
    BuildContext context,
    AuthState auth,
    BaseRegistry? registry,
    String baseId,
  ) {
    final theme = Theme.of(context);
    final users = ref.watch(loginUsersProvider(baseId));
    final bases = registry?.bases ?? const <BaseInfo>[];
    final list = users.value;
    // A demo database that has no creator yet (a ready image,
    // `ledgerd seed-demo`) asks for the first user and still lists its demo
    // users: either can sign in.
    final selected = list == null ? null : _selected(list);
    final mode = selected == null ? null : _modeOf(selected, list!);
    final demo =
        bases.where((b) => b.id == baseId).firstOrNull?.isDemo ?? false;
    return ActionHost(
      key: _host,
      actions: [
        AppAction(
          id: 'login',
          label: switch (mode) {
            null || _Mode.password || _Mode.adminSets => 'Увійти',
            _Mode.setFirst || _Mode.change => 'Задати пароль і увійти',
          },
          shortcut: const SingleActivator(LogicalKeyboardKey.enter),
          primary: true,
          enabled: selected != null && mode != _Mode.adminSets,
          disabledReason: mode == _Mode.adminSets
              ? 'Пароль цій людині задає адміністратор бази'
              : null,
          run: () => _login(baseId, selected!, mode!),
        ),
      ],
      child: TabOrder.fieldsFirst(
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text('Вхід у базу', style: theme.textTheme.headlineSmall),
            if (auth.message case final message?) ...[
              const SizedBox(height: DsSpace.md),
              NoticeBanner(
                key: const Key('login-message'),
                tone: StatusTone.info,
                text: message,
              ),
            ],
            // The demo users of a demo database sign in with the known
            // password.
            if (demo) ...[
              const SizedBox(height: DsSpace.md),
              const NoticeBanner(
                key: Key('login-demo-hint'),
                tone: StatusTone.info,
                icon: DsIcons.key,
                text: demoPasswordHint,
              ),
            ],
            const SizedBox(height: DsSpace.xl),
            if (bases.length > 1)
              Builder(
                builder: (context) => DsDropdownField<String>(
                  key: const Key('login-base'),
                  label: 'База',
                  value: baseId,
                  items: [
                    for (final b in bases)
                      DropdownMenuItem(value: b.id, child: Text(b.name)),
                  ],
                  onChanged: ActionHost.of(context).busy ? null : _selectBase,
                ),
              )
            else
              DsReadOnlyField(
                key: const Key('login-base'),
                label: 'База',
                text:
                    bases.firstOrNull?.name ?? users.value?.base.name ?? baseId,
              ),
            const SizedBox(height: DsSpace.xl),
            users.when(
              skipLoadingOnReload: true,
              loading: () => ref.watch(waitingForUpgradeProvider)
                  // The server upgrades the database in the background after an
                  // update of the program, and the list appears by itself.
                  ? const SizedBox(
                      height: 120,
                      child: Column(
                        mainAxisAlignment: MainAxisAlignment.center,
                        children: [
                          LoadingIndicator(),
                          SizedBox(height: DsSpace.md),
                          Text(
                            'База оновлюється після оновлення програми. '
                            'Зачекайте: вхід відкриється сам',
                            key: Key('login-base-upgrading'),
                            textAlign: TextAlign.center,
                          ),
                        ],
                      ),
                    )
                  : const SizedBox(height: 120, child: LoadingIndicator()),
              error: (e, _) => Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  ErrorPanel(
                    error: e,
                    compact: true,
                    onRetry: () => ref.invalidate(loginUsersProvider(baseId)),
                  ),
                  const SizedBox(height: DsSpace.md),
                  TextButton.icon(
                    key: const Key('login-new-base'),
                    icon: const Icon(DsIcons.add),
                    label: const Text('Створити базу…'),
                    onPressed: () => _show(_View.newBase),
                  ),
                ],
              ),
              data: (u) => switch ((u.needsFirstUser, u.users.isEmpty)) {
                (true, true) => _firstUser(context, u),
                (true, false) => Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    _firstUser(context, u),
                    const SizedBox(height: DsSpace.xxl),
                    _users(
                      context,
                      baseId,
                      u,
                      title: demo
                          ? 'Або увійдіть як демо-користувач'
                          : 'Або виберіть себе зі списку',
                    ),
                  ],
                ),
                (false, _) => _users(context, baseId, u),
              },
            ),
            // Leads to the list of databases: another database, a new one, the
            // reset and the deletion. `serve --db` has one database and no
            // registry.
            if (registry != null) ...[
              const SizedBox(height: DsSpace.lg),
              const Divider(height: 1),
              const SizedBox(height: DsSpace.sm),
              Align(
                alignment: Alignment.centerLeft,
                child: withSemanticsId(
                  'action:login-bases',
                  TextButton.icon(
                    key: const Key('login-bases'),
                    icon: const Icon(DsIcons.database),
                    label: const Text('Керування базами…'),
                    onPressed: () => unawaited(_manageBases()),
                  ),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _firstUser(BuildContext context, AuthUsers users) => Column(
    key: const Key('first-user'),
    crossAxisAlignment: CrossAxisAlignment.stretch,
    mainAxisSize: MainAxisSize.min,
    children: [
      Text(
        users.users.isEmpty
            ? 'У базі «${users.base.name}» ще немає користувачів. Вкажіть, як '
                  'вас показувати в журналі змін. Зміни, зроблені в базі '
                  'раніше, позначено «Система».'
            // Demo users do not manage users: the database's creator becomes
            // its «Адміністратор».
            : 'У базі «${users.base.name}» ще немає адміністратора. Вкажіть, '
                  'як вас показувати в журналі змін: ви станете першим '
                  'користувачем і адміністратором бази.',
      ),
      const SizedBox(height: DsSpace.xl),
      FirstUserFields(onSubmit: (v) => _setup(users.base.id, v)),
    ],
  );

  /// «Хто ви?»: the users of the database. With [title], it is the second way
  /// in, under the form of the first user: nothing there takes the focus by
  /// itself, and nobody can add a user yet.
  Widget _users(
    BuildContext context,
    String baseId,
    AuthUsers users, {
    String? title,
  }) {
    final theme = Theme.of(context);
    final selected = _selected(users);
    final mode = selected == null ? null : _modeOf(selected, users);
    final aside = title != null;
    if (selected == null) {
      return const Text(
        'У базі немає активних користувачів. Попросіть колегу увімкнути вас '
        'в «Адміністрування → Користувачі».',
      );
    }
    _showChosen(selected.id);
    return Focus(
      focusNode: _whoFocus,
      onKeyEvent: (_, event) {
        if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
          return KeyEventResult.ignored;
        }
        switch (event.logicalKey) {
          case LogicalKeyboardKey.arrowDown:
            _move(users, 1);
            return KeyEventResult.handled;
          case LogicalKeyboardKey.arrowUp:
            _move(users, -1);
            return KeyEventResult.handled;
          // Enter signs in from the list and from the password field too
          // (the plain key of an action does not fire in a text field).
          case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
            if (event is KeyDownEvent) {
              unawaited(_host.currentState?.run('login'));
            }
            return KeyEventResult.handled;
          default:
            return KeyEventResult.ignored;
        }
      },
      child: Column(
        key: const Key('login-users'),
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          SectionTitle.minor(title ?? 'Хто ви?'),
          const SizedBox(height: DsSpace.xs),
          Focus(
            focusNode: _listFocus,
            // A user whose password the administrator sets has nothing to type,
            // so the keyboard stays in the list.
            autofocus: mode == _Mode.adminSets && !(aside && _user == null),
            child: DsCard(
              margin: EdgeInsets.zero,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 320),
                child: ListView(
                  shrinkWrap: true,
                  children: [
                    for (final u in users.users)
                      KeyedSubtree(
                        key: u.id == selected.id ? _chosenRow : null,
                        child: ListTile(
                          key: Key('login-user-${u.id}'),
                          dense: true,
                          selected: u.id == selected.id,
                          leading: Icon(
                            u.id == selected.id
                                ? DsIcons.circleOn
                                : DsIcons.circle,
                            size: DsSize.iconMd,
                          ),
                          title: Text(u.display),
                          trailing: u.hasPassword
                              ? const Tooltip(
                                  message: 'Вхід з паролем',
                                  child: Icon(
                                    DsIcons.lock,
                                    size: DsSize.iconSm,
                                  ),
                                )
                              : null,
                          onTap: () => _select(u),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
          const SizedBox(height: DsSpace.lg),
          // Shows who signs in, however the list is scrolled, so that a
          // password is not typed for a user chosen automatically.
          Text.rich(
            key: const Key('login-as'),
            TextSpan(
              children: [
                const TextSpan(text: 'Вхід як: '),
                TextSpan(
                  text: selected.display,
                  style: const TextStyle(fontWeight: DsFontWeight.strong),
                ),
              ],
            ),
          ),
          const SizedBox(height: DsSpace.md),
          if (mode == _Mode.setFirst) ...[
            // There is no login without a password: the user sets one and signs
            // in with it.
            const NoticeBanner(
              key: Key('login-set-password'),
              tone: StatusTone.info,
              icon: DsIcons.key,
              text:
                  'У вас ще немає пароля. Задайте пароль, щоб увійти: '
                  'надалі вхід — лише з ним.',
            ),
            const SizedBox(height: DsSpace.md),
          ],
          if (mode == _Mode.change) ...[
            const NoticeBanner(
              key: Key('login-change-password'),
              tone: StatusTone.info,
              icon: DsIcons.key,
              text: changePasswordText,
            ),
            const SizedBox(height: DsSpace.md),
          ],
          if (mode == _Mode.adminSets)
            // On a network server whoever picks the name first would set the
            // password and take over the account, so the database administrator
            // sets it.
            const NoticeBanner(
              key: Key('login-admin-sets-password'),
              tone: StatusTone.warning,
              icon: DsIcons.shield,
              text: adminSetsPasswordText,
            )
          else ...[
            _enterSignsIn(
              mode == _Mode.password,
              ListenableBuilder(
                listenable: _password,
                builder: (context, _) => FormBuilder(
                  key: _passwordForm,
                  fields: loginPasswordFields(mode == _Mode.password),
                  values: _password.values,
                  errors: _password.errors,
                  // Under the form of the first user, only a user chosen in the
                  // list moves the focus to their password.
                  autofocus: aside && _user == null
                      ? null
                      : loginPasswordField.name,
                  onChanged: _password.set,
                ),
              ),
            ),
            // On a network server (the database administrator gives the first
            // password, `canSetFirstPassword: false`), says where the password
            // comes from. With the program on one's own computer there is
            // nobody to ask, so after a rejected password it says where to find
            // how to set a new one.
            if (mode == _Mode.password)
              if (!users.canSetFirstPassword
                      ? passwordFromAdminHint
                      : _wrongPassword
                      ? passwordForgottenHint
                      : null
                  case final hint?) ...[
                const SizedBox(height: DsSpace.xs),
                Text(
                  hint,
                  key: const Key('login-password-hint'),
                  style: theme.textTheme.bodySmall,
                ),
              ],
          ],
          const SizedBox(height: DsSpace.xl),
          Row(
            children: [
              Expanded(
                child: aside
                    ? const SizedBox.shrink()
                    : Text(
                        'Немає вашого імені? Попросіть колегу додати вас: '
                        'Адміністрування → Користувачі.',
                        style: theme.textTheme.bodySmall,
                      ),
              ),
              const SizedBox(width: DsSpace.lg),
              const ActionButtons(),
            ],
          ),
        ],
      ),
    );
  }

  /// The password of a user who has one is a single field, where Enter is
  /// «Увійти» even when it arrives as the field's action. On the web, an Enter
  /// typed before the browser's input becomes the field's makes the field move
  /// on by itself (`keepEnterKey`), so «demo⏎» typed fast after a user was
  /// chosen would stay on the screen. The new password and its repeat (two
  /// fields) keep the field's action «Далі», which goes on to «Повтор пароля»
  /// (the screen keyboard of a phone; `EnterSubmits` is for a one-field form).
  /// The key Enter signs in from either, through the handler of «Хто ви?».
  Widget _enterSignsIn(bool oneField, Widget form) => oneField
      ? EnterSubmits(
          onSubmit: () => unawaited(_host.currentState?.run('login')),
          child: form,
        )
      : form;
}

/// The login card. In a window wide enough ([_sideFrom]) the program introduces
/// itself beside it, on the surface of the menu, and the card lies on the sheet
/// of the page, as the pages do after the login; in a narrower one the card
/// stands in the middle alone.
class _Frame extends ConsumerWidget {
  const _Frame({required this.child, this.maxWidth = narrow});

  /// The width of the login form.
  static const narrow = 560.0;

  /// The width of the database list: a name and its description in one row, the
  /// buttons on one line.
  static const wide = 760.0;

  /// The window that has room for the program's side, and the shares of the two.
  static const _sideFrom = 1120.0;
  static const _sideShare = 9;
  static const _cardShare = 11;

  final Widget child;
  final double maxWidth;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    // Where a problem cannot be reported before login, the card says to report
    // it after signing in.
    final reports = _reportsHere(ref);
    // The page of the theme under the card.
    final sheet = Material(
      color: DsColors.of(context).page,
      child: Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(DsSpace.xxl),
          child: ConstrainedBox(
            constraints: BoxConstraints(maxWidth: maxWidth),
            child: TitledCard(
              title: 'virno',
              // The logo of the program heads the card.
              mark: const BrandWordmark(
                key: Key('login-logo'),
                label: BrandLogo.name,
                height: 40,
                writes: true,
              ),
              // Where the server accepts it, a problem can be reported before
              // the login too.
              actions: const [_ReportButton()],
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [
                  const SizedBox(height: DsSpace.md),
                  child,
                  if (!reports) ...[
                    const SizedBox(height: DsSpace.lg),
                    Text(
                      reportAfterLoginText,
                      key: const Key('login-report-after-login'),
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ],
                  const SizedBox(height: DsSpace.lg),
                  const _SourceLine(),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    if (MediaQuery.sizeOf(context).width < _sideFrom) return sheet;
    return Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const Expanded(flex: _sideShare, child: _About()),
        Expanded(flex: _cardShare, child: sheet),
      ],
    );
  }
}

/// The licence and the source of the program at the foot of the card: whoever
/// opens the program over the network is offered its source at once, before
/// they sign in (AGPL-3.0, section 13).
class _SourceLine extends ConsumerWidget {
  const _SourceLine();

  Future<void> _open(BuildContext context, WidgetRef ref) async {
    final ok = await ref.read(urlOpenerProvider)(sourceCodeUrl);
    if (!ok && context.mounted) {
      showErrorSnack(
        context,
        const UserError(
          'Не вдалося відкрити посилання $sourceCodeUrl. Скопіюйте його '
          'вручну.',
        ),
      );
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) => Wrap(
    crossAxisAlignment: WrapCrossAlignment.center,
    spacing: DsSpace.xs,
    children: [
      Text(
        'Вільна програма, ліцензія AGPL-3.0',
        style: Theme.of(context).textTheme.bodySmall,
      ),
      withSemanticsId(
        'action:login-source',
        TextButton.icon(
          key: const Key('login-source'),
          icon: const Icon(DsIcons.open),
          label: const Text('Код програми'),
          onPressed: () => unawaited(_open(context, ref)),
        ),
      ),
    ],
  );
}

/// What the program is, beside the login card.
class _About extends StatelessWidget {
  const _About();

  @override
  Widget build(BuildContext context) => const BrandPanel(
    key: Key('login-about'),
    title: 'Біля кожної суми видно, чи її звірено',
    text:
        'Бухгалтерський і податковий облік за законодавством України: від '
        'первинного документа до декларації та фінансової звітності.',
    points: [
      'Проводки видно в кожному документі, а кожне число звіту '
          'розшифровується до документа.',
      'Документ можна ввести з клавіатури, не торкаючись миші.',
      'База — один файл на вашому комп\'ютері чи сервері.',
    ],
  );
}

/// Whether a problem can be reported before login: only where the server
/// accepts the report then; elsewhere the button would always get 1007. A build
/// without its own reporting opens the public page of issues: no login needed.
bool _reportsHere(WidgetRef ref) =>
    ref.watch(authProvider.select((a) => a.reportAccepted)) ||
    ref.watch(reportsOffProvider);

/// The «Повідомити про проблему» button on the login screen and in the first
/// start; nothing where [_reportsHere] is `false`.
class _ReportButton extends ConsumerWidget {
  const _ReportButton();

  @override
  Widget build(BuildContext context, WidgetRef ref) => _reportsHere(ref)
      ? BugReportAnchor(
          child: ToolbarIconButton(
            key: const Key('login-bug-report'),
            tooltip: AppCommands.withKey(
              context,
              'Повідомити про проблему',
              BugReportScope.activator,
            ),
            icon: DsIcons.bug,
            onPressed: () => unawaited(openBugReport(context, ref)),
          ),
        )
      : const SizedBox.shrink();
}

/// `/login/first-user?base=`: the same screen; a database with users shows the
/// list instead.
class FirstUserPage extends StatelessWidget {
  const FirstUserPage({super.key, required this.baseId, this.from});

  final String baseId;
  final String? from;

  @override
  Widget build(BuildContext context) => LoginPage(baseId: baseId, from: from);
}

/// The space around the card of the first start: the page of the theme.
class _FirstRunSpace extends StatelessWidget {
  const _FirstRunSpace({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) =>
      Material(color: DsColors.of(context).page, child: child);
}
