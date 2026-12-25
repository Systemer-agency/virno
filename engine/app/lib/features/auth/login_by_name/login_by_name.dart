import '../../../core/ui/tab_order.dart';

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/meta.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/validation/form_validation.dart';
import '../../../core/validation/validation_errors.dart';
import '../auth_controller.dart';
import '../login_fields.dart';
import '../new_password.dart';

const _baseField = FieldMeta(
  name: 'base',
  label: 'База',
  kind: FieldKind.string,
  hint: 'Назва бази — зазвичай це назва підприємства',
);

const _userField = FieldMeta(
  name: 'user',
  label: 'Ваше ім\'я',
  kind: FieldKind.string,
  hint: 'Як вас записано в базі',
);

/// The password the administrator gave, which the server accepted with
/// `PASSWORD_CHANGE_REQUIRED`, and whose it is.
typedef _Given = ({String baseId, String userId, String password});

/// «Вхід у базу» on a server open to the internet
/// ([AuthStatus.loginByName]): it shows nobody its databases or their users
/// before the login, so the name of the database, the user's own name and the
/// password are typed. This client remembers the names of the last login
/// ([AuthController.lastNames]), and then only the password is typed.
///
/// Enter goes to the next empty field, and signs in once all are filled. A
/// rejection does not say which of the three is wrong (the server does not
/// tell). After the password the administrator gave, the form asks for the
/// user's own.
class LoginByName extends ConsumerStatefulWidget {
  const LoginByName({
    super.key,
    this.baseId,
    this.baseName,
    this.otherBase = false,
    required this.onSignedIn,
    this.onManageBases,
  });

  /// The database whose names the form suggests.
  final String? baseId;

  /// Its name, if the caller knows it better than this client remembers (it was
  /// chosen in «Керування базами»).
  final String? baseName;

  /// «Вийти й обрати іншу базу»: the form starts from the name of the database.
  final bool otherBase;

  /// A session is open; [same] tells that the same person goes on in the same
  /// database, so the page they were on is theirs.
  final void Function({required bool same}) onSignedIn;

  /// «Керування базами…»; `null` hides the button (nobody here can use it).
  final VoidCallback? onManageBases;

  @override
  ConsumerState<LoginByName> createState() => _LoginByNameState();
}

class _LoginByNameState extends ConsumerState<LoginByName> {
  static const _fields = [_baseField, _userField, loginPasswordField];

  final _host = GlobalKey<ActionHostState>();
  late final FormModel _names;
  late final String _start;
  final _namesForm = GlobalKey<FormBuilderState>();

  _Given? _given;

  /// The databases this client has signed in to before.
  late final List<RecentBase> _recent;
  FormModel _own = FormModel(fields: loginPasswordFields(false));
  final _ownForm = GlobalKey<FormBuilderState>();

  @override
  void initState() {
    super.initState();
    _recent = ref.read(authProvider.notifier).recentBases;
    final id = widget.baseId;
    final last = id == null
        ? (base: '', user: '')
        : ref.read(authProvider.notifier).lastNames(id);
    _names = FormModel(
      fields: _fields,
      initial: {
        _baseField.name: widget.baseName ?? last.base,
        _userField.name: last.user,
      },
    );
    _start = widget.otherBase
        ? _baseField.name
        : _empty(_names, _fields) ?? loginPasswordField.name;
  }

  @override
  void dispose() {
    _names.dispose();
    _own.dispose();
    super.dispose();
  }

  /// A database signed in to before: its name and the user's, and only the
  /// password is left to type.
  void _pick(RecentBase chosen) {
    // Off the fields first: a field being typed in keeps its own text.
    _namesForm.currentState?.focusField(loginPasswordField.name);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _names
        ..set(_baseField.name, chosen.base)
        ..set(_userField.name, chosen.user)
        ..set(loginPasswordField.name, '')
        ..errors = null;
    });
  }

  static String _text(FormModel model, FieldMeta field) =>
      model.values[field.name]?.toString() ?? '';

  /// The name of the first empty field of [model]; `null` if all are filled.
  static String? _empty(FormModel model, List<FieldMeta> fields) => fields
      .where((f) => _text(model, f).trim().isEmpty)
      .map((f) => f.name)
      .firstOrNull;

  /// Shows [errors] under the fields of [model] and focuses the first of them.
  void _refuse(
    FormModel model,
    GlobalKey<FormBuilderState> form,
    ValidationErrors errors,
  ) {
    model.errors = errors;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) form.currentState?.focusFirstError();
    });
  }

  void _refuseWith(
    FormModel model,
    GlobalKey<FormBuilderState> form,
    List<FieldMessage> messages,
  ) => _refuse(
    model,
    form,
    ValidationErrors.of(clientValidationError(messages)),
  );

  /// Enter in a field: the first empty field after it, else the button.
  void _enter() {
    if (_given == null) {
      final at = _namesForm.currentState?.focusedField;
      final next = _empty(_names, _fields);
      int place(String? name) => _fields.indexWhere((f) => f.name == name);
      if (next != null && place(at) >= 0 && place(at) < place(next)) {
        _namesForm.currentState?.focusField(next);
        return;
      }
    } else if (_ownForm.currentState?.focusedField == newPasswordField.name &&
        _text(_own, repeatPasswordField).isEmpty) {
      _ownForm.currentState?.focusField(repeatPasswordField.name);
      return;
    }
    unawaited(_host.currentState?.run('login'));
  }

  Future<String?> _signIn() async {
    final password = _text(_names, loginPasswordField);
    final missing = [
      if (_text(_names, _baseField).trim().isEmpty)
        FieldMessage(field: _baseField.name, message: 'Введіть назву бази'),
      if (_text(_names, _userField).trim().isEmpty)
        FieldMessage(field: _userField.name, message: 'Введіть своє ім\'я'),
      if (password.isEmpty)
        FieldMessage(field: loginPasswordField.name, message: 'Введіть пароль'),
    ];
    if (missing.isNotEmpty) {
      _refuseWith(_names, _namesForm, missing);
      return null;
    }
    _names.errors = null;
    final bool same;
    try {
      same = await ref
          .read(authProvider.notifier)
          .loginByName(
            base: _text(_names, _baseField).trim(),
            user: _text(_names, _userField).trim(),
            password: password,
          );
    } on RpcException catch (e) {
      final data = e.data;
      if (e.kind == 'PASSWORD_CHANGE_REQUIRED' && data is Map) {
        if (mounted) {
          _toOwn((
            baseId: data['baseId'].toString(),
            userId: data['userId'].toString(),
            password: password,
          ));
        }
        return null;
      }
      final errors = ValidationErrors.of(e);
      if (_fields.every((f) => errors.fieldMessage(f.name) == null)) rethrow;
      if (mounted) _refuse(_names, _namesForm, errors);
      return null;
    }
    if (mounted) widget.onSignedIn(same: same);
    return null;
  }

  /// The password was right, and the administrator asked the user to set their
  /// own: the new password and its repeat replace the names.
  void _toOwn(_Given given) {
    final old = _own;
    WidgetsBinding.instance.addPostFrameCallback((_) => old.dispose());
    setState(() {
      _own = FormModel(fields: loginPasswordFields(false));
      _given = given;
    });
  }

  Future<String?> _setOwn(_Given given) async {
    final password = _text(_own, newPasswordField);
    final messages = [
      ...newPasswordMessages(
        password,
        missing: 'Введіть пароль',
        repeat: _text(_own, repeatPasswordField),
      ),
      if (password == given.password)
        FieldMessage(field: newPasswordField.name, message: sameAsGivenText),
    ];
    if (messages.isNotEmpty) {
      _refuseWith(_own, _ownForm, messages);
      return null;
    }
    _own.errors = null;
    final bool same;
    try {
      same = await ref
          .read(authProvider.notifier)
          .changeGivenPassword(
            baseId: given.baseId,
            userId: given.userId,
            given: given.password,
            password: password,
          );
    } on RpcException catch (e) {
      final errors = ValidationErrors.of(e);
      if (errors.fieldMessage('currentPassword') case final message?) {
        // The administrator gave another password meanwhile: back to the names,
        // with the message under the password.
        if (mounted) {
          setState(() => _given = null);
          _refuseWith(_names, _namesForm, [
            FieldMessage(field: loginPasswordField.name, message: message),
          ]);
        }
        return null;
      }
      if (errors.fieldMessage(newPasswordField.name) == null) rethrow;
      if (mounted) _refuse(_own, _ownForm, errors);
      return null;
    }
    if (mounted) widget.onSignedIn(same: same);
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final message = ref.watch(authProvider.select((a) => a.message));
    final given = _given;
    return ActionHost(
      key: _host,
      actions: [
        AppAction(
          id: 'login',
          label: given == null ? 'Увійти' : 'Задати пароль і увійти',
          shortcut: const SingleActivator(LogicalKeyboardKey.enter),
          primary: true,
          run: () => given == null ? _signIn() : _setOwn(given),
        ),
      ],
      child: TabOrder.fieldsFirst(
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Wrap(
              alignment: WrapAlignment.spaceBetween,
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: DsSpace.md,
              children: [
                Text('Вхід у базу', style: theme.textTheme.headlineSmall),
                if (given == null && _recent.length > 1) _recentMenu(context),
              ],
            ),
            if (message != null) ...[
              const SizedBox(height: DsSpace.md),
              NoticeBanner(
                key: const Key('login-message'),
                tone: StatusTone.info,
                text: message,
              ),
            ],
            const SizedBox(height: DsSpace.xl),
            _enterGoesOn(
              given == null
                  ? _form(_namesForm, _names, _fields, autofocus: _start)
                  : _ownPassword(),
            ),
            const SizedBox(height: DsSpace.xs),
            if (given == null)
              Text(
                passwordFromAdminHint,
                key: const Key('login-password-hint'),
                style: theme.textTheme.bodySmall,
              ),
            const SizedBox(height: DsSpace.xl),
            const Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [ActionButtons()],
            ),
            if (widget.onManageBases case final manage?) ...[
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
                    onPressed: manage,
                  ),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _recentMenu(BuildContext context) {
    final theme = Theme.of(context);
    final color = theme.colorScheme.primary;
    return withSemanticsId(
      'action:login-recent',
      PopupMenuButton<RecentBase>(
        key: const Key('login-recent'),
        tooltip: 'Бази, у які вже входили звідси',
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
        onSelected: _pick,
        itemBuilder: (_) => [
          ArrowMenu(
            entries: [
              for (final base in _recent)
                PopupMenuItem(
                  key: Key('login-recent-${base.id}'),
                  value: base,
                  child: withSemanticsId('option:${base.id}', Text(base.base)),
                ),
            ],
          ),
        ],
        child: Padding(
          padding: const EdgeInsets.all(DsSpace.sm),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(DsIcons.database, size: DsSize.iconMd, color: color),
              const SizedBox(width: DsSpace.sm),
              Flexible(
                child: Text(
                  'Нещодавні бази',
                  style: theme.textTheme.labelLarge?.copyWith(color: color),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// Enter in the fields of [child] runs [_enter], as a key and as the action
  /// of a field (the keyboard on the screen of a phone, [EnterSubmits]).
  Widget _enterGoesOn(Widget child) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: (_, event) {
      if (event.logicalKey != LogicalKeyboardKey.enter &&
          event.logicalKey != LogicalKeyboardKey.numpadEnter) {
        return KeyEventResult.ignored;
      }
      if (event is KeyDownEvent) _enter();
      return KeyEventResult.handled;
    },
    child: EnterSubmits(onSubmit: _enter, child: child),
  );

  Widget _ownPassword() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    mainAxisSize: MainAxisSize.min,
    children: [
      const NoticeBanner(
        key: Key('login-change-password'),
        tone: StatusTone.info,
        icon: DsIcons.key,
        text: changePasswordText,
      ),
      const SizedBox(height: DsSpace.md),
      _form(
        _ownForm,
        _own,
        loginPasswordFields(false),
        autofocus: newPasswordField.name,
      ),
    ],
  );

  Widget _form(
    GlobalKey<FormBuilderState> key,
    FormModel model,
    List<FieldMeta> fields, {
    required String autofocus,
  }) => ListenableBuilder(
    listenable: model,
    builder: (context, _) => FormBuilder(
      key: key,
      fields: fields,
      values: model.values,
      errors: model.errors,
      autofocus: autofocus,
      selectAutofocused: true,
      onChanged: model.set,
    ),
  );
}
