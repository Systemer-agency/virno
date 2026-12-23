import '../../core/ui/tab_order.dart';

import 'package:material_ui/material_ui.dart';

import '../../core/models/meta.dart';
import '../../core/rpc/rpc_exception.dart';
import '../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../core/ui/actions/action_host/action_host.dart';
import '../../core/ui/actions/app_action.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/form_builder/form_builder.dart';
import '../../core/validation/form_validation.dart';
import '../../core/validation/validation_errors.dart';

/// What «Перший користувач» and «Перший запуск» ask.
class FirstUserValues {
  const FirstUserValues({required this.name, this.position, this.password});

  final String name;
  final String? position;
  final String? password;
}

/// Client-side checks of the first user (the server repeats them):
/// the name is required, a password is required (a login is always with a
/// password), 6–128 characters and typed twice.
Map<String, String> validateFirstUser({
  required String name,
  required String password,
  required String repeat,
}) => {
  if (name.trim().isEmpty) 'name': 'Вкажіть ім\'я',
  if (password.isEmpty) 'password': 'Задайте пароль: вхід — лише з паролем',
  if (password.isNotEmpty && password.length < 6)
    'password': 'Пароль має бути щонайменше 6 символів',
  if (password.length > 128) 'password': 'Пароль — не довше 128 символів',
  if (password != repeat) 'repeat': 'Паролі не збігаються',
};

/// The messages of [validateFirstUser] under the fields of a form, or
/// `null` when there are none.
ValidationErrors? firstUserErrors(Map<String, String> messages) =>
    messages.isEmpty
    ? null
    : ValidationErrors.of(
        clientValidationError([
          for (final e in messages.entries)
            FieldMessage(field: e.key, message: e.value),
        ]),
      );

/// «Ім'я» of the first user.
const firstUserName = FieldMeta(
  name: 'name',
  label: 'Ім\'я',
  kind: FieldKind.string,
  hint: 'Як показувати вас у журналі змін',
);

/// «Пароль» of the first user: required, a login is always with a password.
const firstUserPassword = FieldMeta(
  name: 'password',
  label: 'Пароль',
  kind: FieldKind.string,
  masked: true,
  hint: 'Від 6 до 128 символів; з ним ви входитимете в базу',
);

const _fields = [
  firstUserName,
  FieldMeta(name: 'position', label: 'Посада', kind: FieldKind.string),
  firstUserPassword,
  FieldMeta(
    name: 'repeat',
    label: 'Повтор пароля',
    kind: FieldKind.string,
    masked: true,
  ),
];

/// The «Ім'я», «Посада», «Пароль», «Повтор пароля» fields (a [FormBuilder]) and
/// the button; Enter goes to the next field and then to the button, Ctrl+Enter
/// submits from any field.
class FirstUserFields extends StatefulWidget {
  const FirstUserFields({
    super.key,
    required this.onSubmit,
    this.submitLabel = 'Створити й увійти',
    this.autofocus = true,
  });

  /// Returns when the request is done. Throws [RpcException] with the server's
  /// field messages (shown under the fields); any other error goes to the snack
  /// bar of the action.
  final Future<void> Function(FirstUserValues values) onSubmit;
  final String submitLabel;
  final bool autofocus;

  @override
  State<FirstUserFields> createState() => _FirstUserFieldsState();
}

class _FirstUserFieldsState extends State<FirstUserFields> {
  final _model = FormModel(fields: _fields);
  final _form = GlobalKey<FormBuilderState>();

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  String _text(String name) => _model.values[name]?.toString() ?? '';

  void _showErrors(ValidationErrors errors) {
    _model.errors = errors;
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _form.currentState?.focusFirstError(),
    );
  }

  Future<String?> _submit() async {
    final errors = firstUserErrors(
      validateFirstUser(
        name: _text('name'),
        password: _text('password'),
        repeat: _text('repeat'),
      ),
    );
    if (errors != null) {
      _showErrors(errors);
      return null;
    }
    _model.errors = null;
    try {
      await widget.onSubmit(
        FirstUserValues(
          name: _text('name').trim(),
          position: _text('position').trim(),
          password: _text('password'),
        ),
      );
    } on Object catch (e) {
      final errors = ValidationErrors.of(e);
      final order = FormOrder(fields: [for (final f in _fields) f.name]);
      // A message that matches no field here goes to the snack bar of the
      // action.
      if (errors.isEmpty || errors.unmapped(order).isNotEmpty) rethrow;
      if (mounted) _showErrors(errors);
    }
    return null;
  }

  @override
  Widget build(BuildContext context) => ActionHost(
    actions: [
      AppAction(
        id: 'submit',
        label: widget.submitLabel,
        shortcut: AppCommands.submit,
        primary: true,
        run: _submit,
      ),
    ],
    child: TabOrder.fieldsFirst(
      Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          ListenableBuilder(
            listenable: _model,
            builder: (context, _) => FormBuilder(
              key: _form,
              fields: _fields,
              values: _model.values,
              errors: _model.errors,
              autofocus: widget.autofocus ? firstUserName.name : null,
              onChanged: _model.set,
            ),
          ),
          const SizedBox(height: DsSpace.xl),
          const Align(
            alignment: AlignmentDirectional.centerEnd,
            child: ActionButtons(),
          ),
        ],
      ),
    ),
  );
}
