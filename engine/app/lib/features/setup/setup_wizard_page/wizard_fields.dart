part of 'setup_wizard_page.dart';

/// The fields of the steps: the core form ([_form]) and the amounts the steps
/// lay out themselves ([_amountText]), both with the core editors.
extension _WizardFields on _SetupWizardPageState {
  // --- field helpers -----------------------------------------------------------

  /// An amount at draft [path] that the steps lay out themselves (in a row of
  /// [_fields], [width] wide), with the form editor ([FieldEditor]), as in a
  /// document: grouped while not edited (`20 000,00`), typed without grouping
  /// (`20000,00`); Enter moves on, and a key typed right after it is not lost
  /// (`keepTypedKey`). The draft keeps the wire value (`"20000.00"`). In the
  /// semantics tree the box is `field:<path>`, like a form field.
  Widget _amountText(
    String path,
    String label, {
    double width = 300,
    String? hint,
  }) => SizedBox(
    width: width,
    child: FieldEditor(
      key: Key('setup-$path'),
      meta: FieldMeta(
        name: path,
        label: label,
        kind: FieldKind.amount,
        hint: hint,
      ),
      value: d.get(path),
      errorText: _fieldErrors[path],
      onChanged: (v, _, {required commit}) {
        d.set(path, v);
        _changed(path);
      },
    ),
  );

  /// The draft [fields] on the core [FormBuilder]. A field's name is its path
  /// in the draft (`requisites.code`): what is typed goes there, and [after]
  /// does what else a field changes (the short name follows the full one).
  /// Under a field, the message of [live] (what is typed now is wrong and stops
  /// «Далі») and that of the last failed `org.create` ([_fieldErrors]) show as
  /// errors; a [warnings] text (the check digit of a code, which stops nothing)
  /// shows as the neutral line of the field's state, not as an error.
  Widget _form(
    List<FieldMeta> fields, {
    Map<String, String?> live = const {},
    Map<String, String?> warnings = const {},
    Map<String, String> reprs = const {},
    Map<String, void Function(Object? value, String? repr)> after = const {},
  }) => FormBuilder(
    fields: fields,
    values: {for (final f in fields) f.name: d.get(f.name)},
    reprs: reprs,
    states: FieldStates({
      for (final MapEntry(:key, :value) in warnings.entries)
        if (value != null) key: FieldState(hint: value),
    }),
    errors: ValidationErrors([
      for (final f in fields) ...[
        if (live[f.name] case final m?)
          ValidationError(message: m, path: [f.name]),
        if (_fieldErrors[f.name] case final m?)
          ValidationError(message: m, path: [f.name]),
      ],
    ]),
    onChanged: (name, value, {repr, required commit}) {
      d.set(name, value is String && value.trim().isEmpty ? null : value);
      after[name]?.call(value, repr);
      _changed(name);
    },
  );

  Widget _note(String text) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 4),
    child: Text(text, style: Theme.of(context).textTheme.bodySmall),
  );

  Widget _fields(List<Widget> children) =>
      Wrap(spacing: 16, runSpacing: 12, children: children);
}
