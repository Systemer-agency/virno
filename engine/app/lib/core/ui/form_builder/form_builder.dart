import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../models/field_states.dart';
import '../../models/meta.dart';
import '../../models/quick_fields.dart';
import '../../validation/validation_errors.dart';
import '../actions/app_commands.dart';
import '../ds/ds.dart';
import '../editor_pause.dart';
import '../fields/field_editor/field_editor.dart';
import '../form_grid/form_grid.dart';
import '../input_mode/input_mode.dart';

export '../fields/field_editor/field_editor.dart'
    show EnterSubmits, RevealedPasswords;
export 'form_model.dart';

/// A value typed into field [field] of a [FormBuilder] (with the representation
/// [repr] of a reference). [commit] is `false` while the value is still being
/// typed and `true` once it is final (a choice, Enter, the field lost the
/// focus): a form that asks the server to recalculate does so only on commits.
typedef FormFieldChanged = void Function(
  String field,
  Object? value, {
  String? repr,
  required bool commit,
});

/// A form built from the fields of the model: «the fields + the values → a
/// ready form» («Форми»).
///
/// The builder handles the following for every form:
/// * **which fields:** no service field and no field the server hides
///   ([FieldStates.viewOf]; without [states], by the field's `visibleWhen`),
///   unless the field has an error in [errors]: then it is shown, so that the
///   value the error is about can be corrected. The [quick] form shows only the
///   fields of [isQuickField], the fields the server gives a reason for
///   (`fieldStates.<field>.hint`) and the fields with an error, with «Усі
///   реквізити (ще N)» / «Лише основні» (Alt+A) under them;
/// * **where:** the groups of the model and the grid of [FormLayoutPolicy]; the
///   grid sets a field's width by its kind, and there is no width to pass;
/// * **the editor:** a [FieldEditor] per field, key `field:<name>`: the value
///   and representation come from [values] / [reprs]; it is read-only if the
///   whole form is ([readOnly]) or the metadata or the server says so; it is
///   required as the server says; it shows the options of a list, and under the
///   field the reason for its state and the message of [errors];
/// * **the keyboard:** Enter goes to the next field in visual order (the
///   columns of the grid); a computed field is skipped (one whose value has an
///   explanation is a stop: Shift+F1 explains it), and so is a field the form
///   only shows ([FieldKindView.isShownOnly]);
/// * **the explanations:** with [onExplain], a field whose value the server
///   marks as explained ([FieldStates.isExplained]: the saved version,
///   unchanged since) shows «?» and responds to Shift+F1;
/// * **after a failed save:** [FormBuilderState.focusFirstError] and
///   [FormBuilderState.showError] put the focus in the field, scroll to it
///   smoothly and flash it briefly;
/// * **a period:** with [periods], adjacent date fields `from` and `to` are one
///   field «Період» ([DsPeriodRangeField]).
///
/// The builder keeps no values: what is typed goes to [onChanged].
class FormBuilder extends StatefulWidget {
  const FormBuilder({
    super.key,
    required this.fields,
    required this.values,
    required this.onChanged,
    this.reprs = const {},
    this.states,
    this.errors,
    this.readOnly = false,
    this.reading = false,
    this.quick = false,
    this.quickFields = const [],
    this.prefilled = const {},
    this.onAllFieldsChanged,
    this.org,
    this.choice,
    this.autofocus,
    this.selectAutofocused = false,
    this.onExplain,
    this.periods = false,
    this.marked = const {},
  });

  /// The fields in model order; they are grouped by `facet`.
  final List<FieldMeta> fields;

  /// The values by field name (the wire form of `FieldEditor`).
  final Map<String, Object?> values;

  final FormFieldChanged onChanged;

  /// The representations of references by field name; without one, the value
  /// under `<name>$` in [values] is used.
  final Map<String, String> reprs;

  /// The server's state of the instance: visibility, obligation, locks,
  /// the reason under a field, the variants of a list.
  final FieldStates? states;

  /// The messages of a failed save, shown under the fields.
  final ValidationErrors? errors;

  /// The whole form is read-only.
  final bool readOnly;

  /// The read view ([DsReadView]) of a form that cannot be changed: the values
  /// stand without boxes and hints, and a field with no value is not shown.
  final bool reading;

  /// The quick form: the main fields and the switch «Усі реквізити».
  final bool quick;

  /// What the quick form shows ([isQuickField]): the composition the server
  /// declares (`CatalogTypeMeta.quick`) and the fields the server filled
  /// from the conditions of the choice ([prefilled]).
  final List<String> quickFields;
  final Set<String> prefilled;

  /// Called when the quick form opens all the fields (`true`) or goes back to
  /// the main ones, so that the surrounding view follows: a card grows and
  /// shows its tables.
  final ValueChanged<bool>? onAllFieldsChanged;

  /// The organization the reference pickers are scoped to.
  final String? org;

  /// The choice context of a reference field (its picker filters by it); called
  /// when the picker opens.
  final ChoiceRequest Function(FieldMeta field)? choice;

  /// The name of the field that takes the focus when the form appears.
  final String? autofocus;

  /// The [autofocus] field has its text selected (`FieldEditor
  /// .selectOnAutofocus`): a dialog suggests a value, typing replaces it.
  final bool selectAutofocused;

  /// The fields marked «changed here, not saved yet» ([DsChangedMark]): the
  /// values a module put into an open form, until it is saved.
  final Set<String> marked;

  /// «Пояснення розрахунку» for the value of the named field (Shift+F1, «?»),
  /// offered only where [states] mark the value as explained. `null` means the
  /// form explains nothing (a catalog item, a dialog).
  final ValueChanged<String>? onExplain;

  /// Shows adjacent date fields `from` and `to` as one field «Період»
  /// ([DsPeriodRangeField]): the parameters of a report or a processor, the
  /// period of a dialog. Each end keeps its name, value, identifier
  /// (`field:from`, `field:to`) and messages, and [onChanged] still gets each
  /// end separately. With `false` every date is a separate field: the dates of
  /// a document or a card are facts of the object, each with its own name
  /// («Відрядження з», «Діє до»).
  final bool periods;

  /// Key of the switch «Усі реквізити» / «Лише основні».
  static const allFieldsKey = Key('form-all-fields');

  @override
  State<FormBuilder> createState() => FormBuilderState();
}

class FormBuilderState extends State<FormBuilder> {
  final _grid = GlobalKey<FormGridState>();

  /// One holder per field around its editor, giving access to the focusable
  /// widget inside, whatever the kind of editor.
  final _holders = <String, FocusNode>{};
  final _toggleFocus = FocusNode(debugLabel: 'form-all-fields');

  /// The text of each end of a period field ([FormBuilder.periods]), by
  /// the name of its date field: the way to put the focus into either end.
  final _ends = <String, FocusNode>{};

  /// The end (`to`) a period field draws in the cell of its start, by the name
  /// of the start; empty if there is no period field.
  final _joined = <String, String>{};

  /// «Усі реквізити» of the quick form is on.
  bool _all = false;

  /// The number of flashes requested for each field ([showError],
  /// [DsAttentionFlash]).
  final _pulses = <String, int>{};

  /// The fields shown by the last build, in the order of the model.
  List<String> _shown = const [];

  @override
  void dispose() {
    for (final n in [..._holders.values, ..._ends.values]) {
      n.dispose();
    }
    _toggleFocus.dispose();
    super.dispose();
  }

  bool get _quickNow => widget.quick && !_all;

  /// Whether all the fields are shown: always in a form that is not quick,
  /// after «Усі реквізити» in a quick one.
  bool get showsAll => !_quickNow;

  void _setAll(bool all) {
    if (_all == all) return;
    setState(() => _all = all);
    widget.onAllFieldsChanged?.call(all);
  }

  /// The field whose editor has the keyboard; `null` when none has.
  String? get focusedField => [
    ..._ends.entries,
    ..._holders.entries,
  ].where((e) => e.value.hasFocus).map((e) => e.key).firstOrNull;

  /// The fields whose editors hold typed text that is not their value yet: a
  /// value being typed, a reference search (`EditorPause.typingUnder`; also
  /// while the keyboard is in a panel).
  Set<String> get typingFields => {
    for (final e in [..._ends.entries, ..._holders.entries])
      if (EditorPause.typingUnder(e.value)) e.key,
  };

  /// Focuses the first field with an error in form (visual) order, opening the
  /// whole form if it is quick, and brings it into view with a highlight
  /// ([showError]).
  void focusFirstError() {
    final errors = widget.errors;
    if (errors == null || errors.isEmpty) return;
    final name = errors.firstIn(FormOrder(fields: _order()))?.headerField;
    if (name != null) showError(name);
  }

  /// Focuses field [name] and scrolls to it; if the quick form leaves the field
  /// out, the whole form opens first.
  void focusField(String name) => _open(name, () => _focus(name));

  /// Goes to field [name], which has an error (the first error of a failed
  /// save, «Наступна помилка»): focuses it, scrolls to it smoothly
  /// ([revealSmoothly]) if it is not wholly in view and flashes it briefly
  /// ([DsAttentionFlash]). Returns `false` if the form has no such field
  /// (hidden by the server or not in the model).
  bool showError(String name) {
    if (!_holders.containsKey(name) &&
        !_ends.containsKey(name) &&
        !(_quickNow && widget.fields.any((f) => f.name == name))) {
      return false;
    }
    setState(() => _pulses[name] = (_pulses[name] ?? 0) + 1);
    _open(name, () => _focus(name, smooth: true));
    return true;
  }

  /// Runs [then] once field [name] is in the form: immediately, or after a
  /// quick form that leaves it out has opened all the fields.
  void _open(String name, VoidCallback then) {
    if (_quickNow && !_shown.contains(name)) {
      _setAll(true);
      WidgetsBinding.instance.addPostFrameCallback((_) => then());
      return;
    }
    then();
  }

  void _focus(String name, {bool smooth = false}) {
    // An end of a period field ([FormBuilder.periods]) has its own text field.
    final end = switch (_ends[name]) {
      final n? when n.context != null => n,
      _ => null,
    };
    final holder = end ?? _holders[name];
    final context = holder?.context;
    if (holder == null || context == null || !mounted) return;
    final target =
        end ??
        holder.traversalDescendants.firstOrNull ??
        holder.descendants.where((n) => n.canRequestFocus).firstOrNull;
    if (target != null && target.hasFocus) _selectHidden(target);
    if (smooth) {
      // Touch has no keystrokes to preserve, so the form glides to the field
      // first and only then gives it the focus: a text field would bring its
      // caret into view by itself immediately and cut the glide short. With a
      // keyboard the field gets the focus at once, so nothing typed waits for
      // the motion.
      if (InputModeScope.of(context) == InputMode.touch &&
          !isWhollyInView(context)) {
        unawaited(
          revealSmoothly(context).then((_) {
            if (mounted) target?.requestFocus();
          }),
        );
        return;
      }
      target?.requestFocus();
      unawaited(revealSmoothly(context));
      return;
    }
    target?.requestFocus();
    Scrollable.ensureVisible(
      context,
      alignment: 0.5,
      alignmentPolicy: ScrollPositionAlignmentPolicy.explicit,
    );
  }

  /// A rejected password that still has the keyboard is retyped, not corrected,
  /// since nobody can see where the slip is. All of it is selected, as when a
  /// field gets the focus, so the new one is not appended to the wrong one.
  static void _selectHidden(FocusNode node) {
    final editable = EditorPause.editableOf(node);
    if (editable == null || !editable.widget.obscureText) return;
    final value = editable.textEditingValue;
    editable.userUpdateTextEditingValue(
      value.copyWith(
        selection: TextSelection(
          baseOffset: 0,
          extentOffset: value.text.length,
        ),
      ),
      SelectionChangedCause.keyboard,
    );
  }

  /// The field names in the order of the grid (column after column), or of
  /// the model before the first layout.
  List<String> _order() {
    final plan = _grid.currentState?.plan;
    if (plan == null) return _shown;
    return [
      for (final column in plan.columns)
        for (final g in column)
          for (final row in g.rows)
            for (final c in row) ...[
              c.field.meta.name,
              ?_joined[c.field.meta.name],
            ],
    ];
  }

  /// The start and end of the period field among [fields]: the date fields
  /// `from` and `to`, with the end right after the start; `null` if there is
  /// none (or [FormBuilder.periods] is off).
  (FieldMeta, FieldMeta)? _periodPair(List<FieldMeta> fields) {
    if (!widget.periods) return null;
    for (var i = 0; i + 1 < fields.length; i++) {
      final (from, to) = (fields[i], fields[i + 1]);
      if (from.name == 'from' &&
          to.name == 'to' &&
          from.kind == FieldKind.date &&
          to.kind == FieldKind.date) {
        return (from, to);
      }
    }
    return null;
  }

  void _toggle() {
    final hadFocus = _holders.entries
        .where((e) => e.value.hasFocus)
        .map((e) => e.key)
        .firstOrNull;
    _setAll(!_all);
    // «Лише основні» removed the focused field: the switch takes the focus
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (hadFocus != null && !_shown.contains(hadFocus)) {
        _toggleFocus.requestFocus();
      }
    });
  }

  /// Whether [f] has nothing to show: neither a value nor the name of one
  /// ([FieldMeta.reprKey]).
  bool _empty(FieldMeta f) {
    bool blank(Object? v) =>
        v == null ||
        (v is String && v.trim().isEmpty) ||
        (v is Iterable && v.isEmpty) ||
        (v is Map && v.isEmpty);
    return blank(widget.values[f.name]) &&
        blank(widget.reprs[f.name] ?? widget.values[f.reprKey]);
  }

  @override
  Widget build(BuildContext context) {
    final states = widget.states ?? FieldStates.unknown;
    final errors = widget.errors;
    final shown = <String>[];
    var left = 0;
    // A period field: both ends visible, drawn in the cell of the start.
    final pair = _periodPair(widget.fields);
    final period = switch (pair) {
      (final from, final to) => (
        states.viewOf(from, widget.values),
        states.viewOf(to, widget.values),
      ),
      null => null,
    };
    final joined = period != null && period.$1.visible && period.$2.visible;
    _joined
      ..clear()
      ..addAll({if (joined) pair!.$1.name: pair.$2.name});
    final groups = FormLayoutPolicy.groups(
      typeFields: widget.fields,
      cell: (field) {
        if (field.service) return null;
        if (joined && field.name == pair!.$2.name) return null;
        final view = states.viewOf(field, widget.values);
        // A field that the server addresses an error to is shown even while its
        // condition hides it, because the error is about its value and the
        // accountant clears it right there (a residual value typed on 104, then
        // the account changed to 112).
        if (!view.visible && errors?.fieldMessage(field.name) == null) {
          return null;
        }
        final f = view.meta;
        // In the read view a field with nothing in it says nothing.
        if (widget.reading &&
            errors?.fieldMessage(f.name) == null &&
            _empty(f) &&
            (!joined || field.name != pair!.$1.name || _empty(pair.$2))) {
          return null;
        }
        if (joined && field.name == pair!.$1.name) {
          final (fromView, toView) = period;
          shown.addAll([f.name, toView.meta.name]);
          return FormGridField(
            meta: FieldMeta(
              name: f.name,
              label: DsPeriodRangeField.defaultLabel,
              kind: FieldKind.date,
              required: f.required || toView.meta.required,
              facet: f.facet,
            ),
            span: FormSpan.m,
            child: _period(fromView, toView),
          );
        }
        // A field the server gives a reason for matters for this item, such as
        // «Дія Сіті: вид діяльності» of an item of a resident.
        final main =
            isQuickField(
              f,
              quick: widget.quickFields,
              prefilled: widget.prefilled,
            ) ||
            view.hint != null ||
            errors?.fieldMessage(f.name) != null;
        if (!main) left++;
        if (_quickNow && !main) return null;
        shown.add(f.name);
        return FormGridField(meta: f, child: _editor(f, view));
      },
    );
    _shown = shown;
    final toggle = widget.quick && left > 0;
    Widget body = DsReadView(
      on: widget.reading,
      child: FocusTraversalGroup(
        child: FormGrid(key: _grid, groups: groups),
      ),
    );
    if (toggle) {
      final quick = _quickNow;
      body = Focus(
        canRequestFocus: false,
        skipTraversal: true,
        // Alt+A by the place of the key: the Ukrainian layout types «ф»
        // there.
        onKeyEvent: (_, event) {
          if (event is! KeyDownEvent ||
              !HardwareKeyboard.instance.isAltPressed ||
              HardwareKeyboard.instance.isControlPressed) {
            return KeyEventResult.ignored;
          }
          if (event.physicalKey != PhysicalKeyboardKey.keyA &&
              event.logicalKey != LogicalKeyboardKey.keyA) {
            return KeyEventResult.ignored;
          }
          _toggle();
          return KeyEventResult.handled;
        },
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            body,
            const SizedBox(height: DsSpace.md),
            FormUnit(
              child: Align(
                alignment: AlignmentDirectional.centerStart,
                child: Tooltip(
                  message: AppCommands.withKey(
                    context,
                    quick
                        ? 'Показати всі реквізити'
                        : 'Лишити основні реквізити',
                    const SingleActivator(LogicalKeyboardKey.keyA, alt: true),
                  ),
                  child: TextButton.icon(
                    key: FormBuilder.allFieldsKey,
                    focusNode: _toggleFocus,
                    onPressed: _toggle,
                    icon: Icon(quick ? DsIcons.expandAll : DsIcons.collapseAll),
                    label: Text(
                      quick ? 'Усі реквізити (ще $left)' : 'Лише основні',
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      );
    }
    return body;
  }

  /// The period field of the date fields [from] and [to]
  /// ([FormBuilder.periods]): one cell, both ends.
  Widget _period(FieldView from, FieldView to) {
    final holder = _holders.putIfAbsent(
      from.meta.name,
      () => FocusNode(debugLabel: 'form-field:${from.meta.name}'),
    );
    FocusNode end(String name) =>
        _ends.putIfAbsent(name, () => FocusNode(debugLabel: 'period:$name'));
    final errors = widget.errors;
    return Focus(
      focusNode: holder,
      canRequestFocus: false,
      skipTraversal: true,
      // A flash over the frame for an error of either end ([showError]).
      child: DsAttentionFlash(
        pulse: (_pulses[from.meta.name] ?? 0) + (_pulses[to.meta.name] ?? 0),
        child: DsPeriodRangeField(
          key: ValueKey('field:${from.meta.name}'),
          from: from.meta,
          to: to.meta,
          fromValue: widget.values[from.meta.name],
          toValue: widget.values[to.meta.name],
          readOnly: widget.readOnly,
          autofocus: widget.autofocus == from.meta.name,
          selectOnAutofocus: widget.selectAutofocused,
          fromFocusNode: end(from.meta.name),
          toFocusNode: end(to.meta.name),
          helperText: from.hint ?? to.hint,
          errorText:
              errors?.fieldMessage(from.meta.name) ??
              errors?.fieldMessage(to.meta.name),
          onChanged: (field, v, {required commit}) =>
              widget.onChanged(field, v, commit: commit),
        ),
      ),
    );
  }

  Widget _editor(FieldMeta f, FieldView view) {
    final holder = _holders.putIfAbsent(
      f.name,
      () => FocusNode(debugLabel: 'form-field:${f.name}'),
    );
    final choice = widget.choice;
    final explain = widget.onExplain;
    final explained =
        explain != null &&
        (widget.states ?? FieldStates.unknown).isExplained(f.name);
    return Focus(
      focusNode: holder,
      canRequestFocus: false,
      skipTraversal: true,
      // Enter and Tab skip a computed field, which the server fills; one with
      // an explanation is a stop, where Shift+F1 explains it. A field the form
      // only shows (a block of analytics left whole, «Розподіл» of a split row;
      // [FieldKindView.isShownOnly]) is skipped too: nothing is typed into it,
      // so Enter would stay there.
      descendantsAreTraversable:
          (!f.computed || explained) && !f.kind.isShownOnly,
      child: DsAttentionFlash(
        pulse: _pulses[f.name] ?? 0,
        child: DsChangedMark(
          marked: widget.marked.contains(f.name),
          child: FieldEditor(
            key: ValueKey('field:${f.name}'),
            meta: f,
            value: widget.values[f.name],
            repr: widget.reprs[f.name] ?? widget.values[f.reprKey]?.toString(),
            org: widget.org,
            readOnly: widget.readOnly,
            autofocus: widget.autofocus == f.name,
            selectOnAutofocus: widget.selectAutofocused,
            options: view.options,
            disabledOptions: view.disabledOptions,
            stateHint: view.hint,
            errorText: widget.errors?.fieldMessage(f.name),
            choice: choice == null ? null : () => choice(f),
            onExplain: explained ? () => explain(f.name) : null,
            onChanged: (v, r, {required commit}) =>
                widget.onChanged(f.name, v, repr: r, commit: commit),
          ),
        ),
      ),
    );
  }
}
