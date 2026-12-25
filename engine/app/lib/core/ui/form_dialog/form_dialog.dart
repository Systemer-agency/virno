import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../models/field_states.dart';
import '../../models/meta.dart';
import '../../rpc/rpc_exception.dart';
import '../../validation/form_validation.dart';
import '../../validation/livr_messages.dart';
import '../../validation/validation_errors.dart';
import '../actions/app_commands.dart';
import '../app_dialog/app_dialog.dart';
import '../ds/ds.dart';
import '../error_view/error_view.dart';
import '../form_builder/form_builder.dart';
import '../unsaved_guard/unsaved_guard.dart';

export '../dialog_size.dart' show DialogSize;

/// Opens a dialog with a few fields (a [FormBuilder] form of [fields],
/// «Скасувати» and the main button [saveLabel]) and returns what [save]
/// returned, or `null` if the dialog was cancelled («Форми»).
///
/// The dialog handles the following:
/// * Ctrl+Enter saves; Enter in the last field goes to the main button, and in
///   the only field to type in it saves ([EnterSubmits]); with no field to type
///   in, the main button has the focus;
/// * an empty required field is rejected before [save] with the server's text;
/// * while [save] runs, the main button is busy and a second press does
///   nothing; on success the dialog closes with its result;
/// * error 1001: the messages go under the fields and the focus moves to the
///   first one; a message without a field, and any other error, shows as a
///   banner above the fields;
/// * with changes, Esc and «Скасувати» ask first; a click beside the dialog
///   does not close it while it has changes.
///
/// [id] names the dialog: semantics `dialog:<id>`, keys `<id>-dialog`,
/// `<id>-save`, `<id>-cancel`; the fields are `field:<name>`. [save] gets the
/// values in the form's wire form (a reference with its representation under
/// `<name>$`). [org] scopes the pickers of the reference fields.
Future<T?> showFormDialog<T>(
  BuildContext context, {
  required String id,
  required String title,
  required List<FieldMeta> fields,
  required Future<T> Function(Map<String, Object?> values) save,
  Map<String, Object?> initial = const {},
  String saveLabel = 'Записати',
  DialogSize size = DialogSize.medium,
  String? org,
}) => showAppDialog<T>(
  context,
  builder: (_) => FormDialog<T>(
    id: id,
    title: title,
    fields: fields,
    save: save,
    initial: initial,
    saveLabel: saveLabel,
    size: size,
    org: org,
  ),
);

/// Another way to save a [FormDialog] («Прибрати пароль»): a button
/// between «Скасувати» and the main one, key `<id>-<this id>`.
class FormDialogAction<T> {
  const FormDialogAction({
    required this.id,
    required this.label,
    required this.save,
  });

  final String id;
  final String label;
  final Future<T> Function(Map<String, Object?> values) save;
}

/// Thrown by the save of a [FormDialog] when the user declines a question asked
/// during it (a write into closed months): the dialog stays as it was, with
/// what is typed and without a banner.
class SaveDeclined implements Exception {
  const SaveDeclined();
}

/// The step a [FormDialog] shows after a successful save instead of closing:
/// what was made, to read or copy once (an agent's token and settings, the
/// number of a sent bug report). «Готово» (Ctrl+Enter) and Esc close the dialog
/// with the result of the save. «Готово» has the focus unless [focusDone] is
/// off (a step whose content takes the focus: Enter copies the first thing to
/// paste). Keys: the dialog `<id>-result`, «Готово» `<id>-done`.
class FormDialogResult<T> {
  const FormDialogResult({
    required this.build,
    this.title,
    this.actions,
    this.onShown,
    this.focusDone = true,
  });

  /// «Готово» takes the focus when the step appears.
  final bool focusDone;

  /// The title of the step; `null` uses the title of the form.
  final String Function(T result)? title;

  /// The content of the step.
  final Widget Function(BuildContext context, T result) build;

  /// Buttons beside «Готово» («Відкрити повідомлення»).
  final List<Widget> Function(BuildContext context, T result)? actions;

  /// Called once when the step appears (a secret on the screen: no
  /// screenshot of a bug report while it is shown).
  final void Function(T result)? onShown;
}

/// The data for building the content under the fields of a [FormDialog]
/// ([FormDialog.below]): the values typed so far, whether the save is running,
/// and the save's messages for the values that content edits itself
/// ([FormDialog.outside], such as a user's roles as a list of boxes).
class FormDialogScope {
  const FormDialogScope({
    required this.values,
    required this.busy,
    required this.fieldMessages,
    required this.edited,
  });

  final Map<String, Object?> values;
  final bool busy;

  /// The messages of the last save (1001, or a [clientValidationError] of
  /// the save) for the names of [FormDialog.outside], joined by lines.
  final Map<String, String> fieldMessages;

  /// Call when the value [name] of [FormDialog.outside] is edited: its message
  /// is removed, as a field's is when the user types in it.
  final void Function(String name) edited;
}

/// The dialog of [showFormDialog] as a widget, for callers that open it with
/// `showAppDialog(builder: …)`. [message] is shown above the fields; [actions]
/// are the other ways to save.
///
/// A form whose save is not the end of it builds on the same dialog, so the
/// busy button, the error banner, the messages under the fields and the
/// question about unsaved changes remain the core's:
/// * [header] goes above the fields, and [below] under them, following the
///   typed values (a warning about the chosen access, the preview of a
///   screenshot, a list of boxes that the dialog's caller keeps itself, named
///   in [outside], with [changed] telling whether it was touched);
/// * [result] is the step shown after the save instead of closing;
/// * [onEdited] makes one typed value follow another (a date that follows the
///   date of an entry until it is typed on its own).
class FormDialog<T> extends StatefulWidget {
  const FormDialog({
    super.key,
    required this.id,
    required this.title,
    required this.fields,
    required this.save,
    this.initial = const {},
    this.saveLabel = 'Записати',
    this.size = DialogSize.medium,
    this.org,
    this.message,
    this.actions = const [],
    this.choice,
    this.header,
    this.below,
    this.check,
    this.outside = const {},
    this.changed,
    this.result,
    this.onEdited,
    this.icon,
    this.saveIcon = DsIcons.tick,
    this.autofocus,
    this.dismiss = DialogDismiss.cancel,
  });

  final String id;
  final String title;
  final List<FieldMeta> fields;
  final Future<T> Function(Map<String, Object?> values) save;
  final Map<String, Object?> initial;
  final String saveLabel;
  final DialogSize size;
  final String? org;
  final String? message;
  final List<FormDialogAction<T>> actions;

  /// The choice context of a reference or account field in a form the server
  /// describes ([ChoiceForm]), built from the values typed so far: the pickers
  /// list what the server's choice for the field allows.
  final ChoiceRequest Function(FieldMeta field, Map<String, Object?> values)?
  choice;

  /// Above the fields, under [message].
  final Widget? header;

  /// Under the fields; rebuilt as the values change.
  final Widget Function(BuildContext context, FormDialogScope scope)? below;

  /// Checks of values beyond `required` (a password and its repeat, a list of
  /// boxes that must not be left empty): their messages appear with those of
  /// the empty required fields, before [save].
  final List<FieldMessage> Function(Map<String, Object?> values)? check;

  /// The names of the values [below] edits itself: their messages go to
  /// [FormDialogScope.fieldMessages], not to the banner.
  final Set<String> outside;

  /// Whether [below] holds changes, in which case Esc also asks first.
  final bool Function()? changed;

  /// The step after the save; with `null` the dialog closes with the result.
  final FormDialogResult<T>? result;

  /// Called when the user sets [field] to a value: [set] writes the values that
  /// follow it ([before] holds the values before the edit, [values] those
  /// after).
  final void Function(
    String field,
    Map<String, Object?> before,
    Map<String, Object?> values,
    void Function(String field, Object? value) set,
  )?
  onEdited;

  /// The icon of the title.
  final IconData? icon;

  /// The icon of the main button.
  final IconData saveIcon;

  /// The field that takes the focus when the dialog opens; `null` means the
  /// first one to type in.
  final String? autofocus;

  /// The first button of the row: «Скасувати», or «Пізніше» of an offer.
  final DialogDismiss dismiss;

  @override
  State<FormDialog<T>> createState() => _FormDialogState<T>();
}

class _FormDialogState<T> extends State<FormDialog<T>> {
  late final _model = FormModel(fields: widget.fields, initial: widget.initial);
  final _form = GlobalKey<FormBuilderState>();
  bool _saving = false;

  /// The banner's error, one that belongs to no field.
  Object? _banner;

  /// The messages of the last save for [FormDialog.outside].
  Map<String, String> _outside = const {};

  /// The result of the save, shown by [FormDialog.result].
  ({T value})? _done;

  /// The save closed the dialog: nothing to ask about.
  bool _written = false;

  bool get _changed =>
      _done == null && (_model.changed || (widget.changed?.call() ?? false));

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  /// What is rejected before the save: the empty required fields the form
  /// shows, with the server's texts (`Не заповнено поле «…»`), and the messages
  /// of [FormDialog.check] for the other fields. They come together, as the
  /// server returns all the errors of a form at once; `null` if there is
  /// nothing.
  Object? _refused() {
    final values = _model.values;
    final messages = <FieldMessage>[];
    for (final field in widget.fields) {
      if (field.service) continue;
      final view = FieldStates.unknown.viewOf(field, values);
      final v = values[field.name];
      if (view.visible && view.required && (v == null || '$v'.trim() == '')) {
        messages.add(
          FieldMessage(
            field: field.name,
            message: livrMessage(
              livrRequiredCode,
              field.name,
              LivrFieldLabel(label: field.label, kind: field.kind),
              null,
              null,
            ),
          ),
        );
      }
    }
    final empty = {for (final m in messages) m.field};
    for (final m in widget.check?.call(values) ?? const <FieldMessage>[]) {
      if (!empty.contains(m.field)) messages.add(m);
    }
    return messages.isEmpty ? null : clientValidationError(messages);
  }

  Future<void> _submit(
    Future<T> Function(Map<String, Object?> values) save,
  ) async {
    if (_saving) return;
    if (_refused() case final refused?) {
      _failed(refused);
      return;
    }
    setState(() {
      _saving = true;
      _banner = null;
      _outside = const {};
    });
    try {
      final result = await save(_model.values);
      if (!mounted) return;
      final step = widget.result;
      if (step == null) {
        _written = true;
        Navigator.of(context).pop(result);
        return;
      }
      step.onShown?.call(result);
      setState(() {
        _saving = false;
        _done = (value: result);
      });
    } on Object catch (e) {
      if (mounted) _failed(e);
    }
  }

  /// The save failed with [e] (or was refused before it): the messages
  /// under the fields with the focus on the first one, those of
  /// [FormDialog.outside] to [FormDialog.below], the rest in the banner.
  void _failed(Object e) {
    if (e is SaveDeclined) {
      setState(() => _saving = false);
      return;
    }
    final all = ValidationErrors.of(e);
    final outside = <String, String>{};
    for (final m in all.all) {
      if (widget.outside.contains(m.key)) {
        outside[m.key] = [?outside[m.key], m.message].join('\n');
      }
    }
    final errors = ValidationErrors([
      for (final m in all.all)
        if (!widget.outside.contains(m.key)) m,
    ]);
    final order = FormOrder(fields: [for (final f in widget.fields) f.name]);
    final unmapped = errors.unmapped(order);
    setState(() {
      _saving = false;
      _outside = outside;
      _banner = all.isEmpty
          ? e
          : unmapped.isEmpty
          ? null
          : _onlyUnmapped(e, unmapped);
    });
    _showErrors(errors);
  }

  /// The banner for a 1001 that also has field messages shows only the general
  /// ones; the rest appear under their fields.
  static Object _onlyUnmapped(Object e, List<ValidationError> unmapped) {
    if (e is! RpcException ||
        unmapped.length == ValidationErrors.of(e).length) {
      return e;
    }
    return RpcException(
      code: e.code,
      message: e.message,
      data: {
        'messages': [
          for (final m in unmapped)
            {'field': ?m.fieldPath, 'message': m.message},
        ],
      },
    );
  }

  void _showErrors(ValidationErrors errors) {
    _model.errors = errors.isEmpty ? null : errors;
    if (errors.isEmpty) return;
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _form.currentState?.focusFirstError(),
    );
  }

  /// Esc and «Скасувати»: [UnsavedGuard] asks first if something is typed; they
  /// do nothing while the save runs.
  void _cancel() {
    if (_saving) return;
    unawaited(Navigator.of(context).maybePop(_done?.value));
  }

  @override
  Widget build(BuildContext context) {
    final id = widget.id;
    final save = widget.save;
    return ListenableBuilder(
      listenable: _model,
      // Esc, «Скасувати», a click beside the dialog, browser «Назад» and
      // leaving the page under the dialog all ask before typed input is lost
      builder: (context, _) => UnsavedGuard(
        dirty: () => !_written && _changed,
        changes: _model,
        save: () async {
          await _submit(widget.save);
          return _written;
        },
        discard: () {},
        keyPrefix: '${widget.id}-unsaved',
        title: 'Закрити «${widget.title}»?',
        message:
            'Введене не записано. Якщо закрити без запису, його буде '
            'втрачено.',
        child: Actions(
          actions: {
            DismissIntent: CallbackAction<DismissIntent>(
              onInvoke: (_) {
                _cancel();
                return null;
              },
            ),
          },
          // Traversal goes through the fields, the main button, then the rest
          // of the row, so Enter in the last field reaches the main button.
          child: FocusTraversalGroup(
            policy: OrderedTraversalPolicy(),
            child: _done != null
                ? _resultStep(context)
                : AppDialog(
                    key: Key('$id-dialog'),
                    // `dialog:<id>` of the semantics tree
                    semanticsId: id,
                    title: widget.title,
                    icon: widget.icon,
                    size: widget.size,
                    fitContent: true,
                    dismiss: widget.dismiss,
                    dismissKey: Key('$id-cancel'),
                    dismissEnabled: !_saving,
                    onDismiss: _cancel,
                    actions: [
                      for (final a in widget.actions)
                        FocusTraversalOrder(
                          order: const NumericFocusOrder(3),
                          child: TextButton(
                            key: Key('$id-${a.id}'),
                            onPressed: _saving
                                ? null
                                : () => unawaited(_submit(a.save)),
                            child: Text(a.label),
                          ),
                        ),
                    ],
                    primary: DialogPrimary.button(
                      order: 2,
                      key: Key('$id-save'),
                      // A dialog with no field to type in (a confirmation with
                      // a message) focuses the main button, so Enter and
                      // Ctrl+Enter work immediately («Затвердити фінансову
                      // звітність»).
                      autofocus: _firstEditable() == null,
                      // A question of the save over the dialog (a write into
                      // closed months): the button waits without spinning.
                      busy:
                          _saving &&
                          (ModalRoute.of(context)?.isCurrent ?? true),
                      onPressed: () => unawaited(_submit(save)),
                      icon: widget.saveIcon,
                      label: KeyLabel(
                        AppCommands.withKey(
                          context,
                          widget.saveLabel,
                          AppCommands.submit,
                        ),
                      ),
                    ),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        if (_banner case final error?) ...[
                          ErrorBanner(
                            error: error,
                            onClose: () => setState(() => _banner = null),
                          ),
                          const SizedBox(height: DsSpace.lg),
                        ],
                        if (widget.message case final message?) ...[
                          Text(message),
                          const SizedBox(height: DsSpace.lg),
                        ],
                        if (widget.header case final header?) ...[
                          header,
                          const SizedBox(height: DsSpace.lg),
                        ],
                        FocusTraversalOrder(
                          order: const NumericFocusOrder(1),
                          child: _enterSubmits(
                            save,
                            FormBuilder(
                              key: _form,
                              fields: widget.fields,
                              values: _model.values,
                              reprs: _model.reprs,
                              errors: _model.errors,
                              org: widget.org,
                              choice: switch (widget.choice) {
                                final choice? => (f) => choice(
                                  f,
                                  _model.values,
                                ),
                                null => null,
                              },
                              autofocus: widget.autofocus ?? _firstEditable(),
                              // Typing replaces a suggested value (the name of
                              // a new database).
                              selectAutofocused: true,
                              onChanged: _edited,
                            ),
                          ),
                        ),
                        if (widget.below case final below?)
                          FocusTraversalOrder(
                            order: const NumericFocusOrder(1.5),
                            child: below(
                              context,
                              FormDialogScope(
                                values: _model.values,
                                busy: _saving,
                                fieldMessages: _outside,
                                edited: (name) {
                                  if (!_outside.containsKey(name)) return;
                                  setState(
                                    () =>
                                        _outside = {..._outside}..remove(name),
                                  );
                                },
                              ),
                            ),
                          ),
                      ],
                    ),
                  ),
          ),
        ),
      ),
    );
  }

  /// A value typed: set, then what follows it ([FormDialog.onEdited]).
  void _edited(
    String field,
    Object? value, {
    String? repr,
    required bool commit,
  }) {
    final before = Map<String, Object?>.of(_model.values);
    _model.set(field, value, repr: repr, commit: commit);
    widget.onEdited?.call(
      field,
      before,
      _model.values,
      (f, v) => _model.set(f, v),
    );
  }

  Widget _resultStep(BuildContext context) {
    final step = widget.result!;
    final value = _done!.value;
    final id = widget.id;
    return AppDialog(
      key: Key('$id-result'),
      semanticsId: '$id-result',
      title: step.title?.call(value) ?? widget.title,
      icon: widget.icon,
      size: widget.size,
      fitContent: true,
      dismiss: DialogDismiss.none,
      // Esc closes with the result too
      dismissResult: value,
      actions: [...?step.actions?.call(context, value)],
      primary: DialogPrimary.button(
        key: Key('$id-done'),
        autofocus: step.focusDone,
        onPressed: () => Navigator.of(context).pop(value),
        icon: DsIcons.tick,
        label: KeyLabel(
          AppCommands.withKey(context, 'Готово', AppCommands.submit),
        ),
      ),
      child: step.build(context, value),
    );
  }

  /// In a dialog with one field to type in (the name of a database or a
  /// variant), Enter saves, like Ctrl+Enter. With more fields Enter moves from
  /// field to field.
  Widget _enterSubmits(
    Future<T> Function(Map<String, Object?> values) save,
    Widget form,
  ) {
    if (_editable().length != 1) return form;
    return EnterSubmits(onSubmit: () => unawaited(_submit(save)), child: form);
  }

  /// The fields to type in, in order.
  Iterable<FieldMeta> _editable() => widget.fields.where(
    (f) =>
        !f.service &&
        !f.computed &&
        !f.readOnly &&
        FieldStates.unknown.viewOf(f, widget.initial).visible,
  );

  /// The field that takes the focus when the dialog opens.
  String? _firstEditable() => _editable().firstOrNull?.name;
}
