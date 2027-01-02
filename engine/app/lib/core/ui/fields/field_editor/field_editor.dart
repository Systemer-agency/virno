import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../format/digit_code.dart';
import '../../../format/formatters.dart';
import '../../../format/period.dart';
import '../../../format/period_range.dart';
import '../../../models/actions.dart';
import '../../../models/catalog.dart';
import '../../../models/meta.dart';
import '../../../providers.dart';
import '../../../session.dart';
import '../../catalog_card.dart';
import '../../data_display.dart';
import '../../actions/action_host/action_host.dart';
import '../../actions/app_commands.dart';
import '../../ds/ds.dart';
import '../../editor_pause.dart';
import '../../error_view/error_view.dart';
import '../../input_mode/input_mode.dart';
import '../../pickers/pickers.dart';
import '../../typed_ahead.dart';

// The code that types a key whose text the web has not delivered lives with the
// rest of the typing-ahead code; the fields of the screens and their tests
// import it through this library.
export '../../typed_ahead.dart'
    show
        browserFocusedFieldId,
        browserTextFieldHasFocus,
        keepEnterKey,
        keepTypedKey,
        refKeepsTypedKeys;

part 'text_editor.dart';
part 'bool_editor.dart';
part 'enum_editor.dart';
part 'date_editor.dart';
part 'period_editor.dart';
part 'ref_editor.dart';
part 'ref_suggest.dart';
part 'open_chosen.dart';
part 'list_editor.dart';
part 'suggested.dart';

/// Called when a field value changes. [commit] is `false` for intermediate
/// keystrokes and `true` once the user finished editing (focus left, Enter,
/// or a discrete choice such as a picker). Consumers trigger `doc.recalculate`
/// only on commits.
typedef FieldChanged = void Function(
  Object? value,
  String? repr, {
  required bool commit,
});

/// Enter in a one-line text field under this widget runs [onSubmit] instead of
/// moving to the next field. A dialog with one input field (the name of a new
/// database, the name that confirms its deletion) is confirmed with Enter, like
/// a prompt in a desktop program. A dialog with several fields does not use it:
/// there Enter moves from field to field and Ctrl+Enter saves.
class EnterSubmits extends InheritedWidget {
  const EnterSubmits({super.key, required this.onSubmit, required super.child});

  final VoidCallback onSubmit;

  static VoidCallback? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<EnterSubmits>()?.onSubmit;

  @override
  bool updateShouldNotify(EnterSubmits old) => old.onSubmit != onSubmit;
}

/// Password fields under it initially show the typed text: in the field of a
/// new password that is typed once, without a repeat, the user sees a slip
/// immediately. Only the initial state changes: the field's eye button hides
/// the text, and it remains a password field (no suggestions, no
/// autocorrection, nothing kept by the browser).
class RevealedPasswords extends InheritedWidget {
  const RevealedPasswords({super.key, required super.child});

  /// Outside a build (the start of a field): without a dependency.
  static bool peek(BuildContext context) =>
      context.getInheritedWidgetOfExactType<RevealedPasswords>() != null;

  @override
  bool updateShouldNotify(RevealedPasswords old) => false;
}

/// What the user may not do with the objects named by the reference fields
/// under this widget ([RefAccess], `refAccess` in the form response). Document
/// forms and catalog cards wrap their fields and tables in it. A field of a
/// kind the user cannot open keeps its value and its choice (F4). «Відкрити»
/// (Ctrl+Shift+F4) is disabled with the reason, which the key also reports, and
/// «Створити» in the list under the field says why it cannot run. Without a
/// scope nothing is restricted.
class RefAccessScope extends InheritedWidget {
  const RefAccessScope({super.key, required this.access, required super.child});

  final RefAccess access;

  static RefAccess of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<RefAccessScope>()?.access ??
      RefAccess.all;

  /// [of] outside a build (a key, a click): without a dependency.
  static RefAccess peek(BuildContext context) =>
      context.getInheritedWidgetOfExactType<RefAccessScope>()?.access ??
      RefAccess.all;

  @override
  bool updateShouldNotify(RefAccessScope old) => !identical(old.access, access);
}

/// A date field that is one end of a period: the `DsPeriodRangeField` frame
/// draws «01.03.2026 — 31.03.2026» with two of them. The date is typed as in
/// every date field (the same editor: short forms, `+`, `-`, `т`, no typed
/// digit lost). A period end differs in what the frame handles for both ends:
/// * it has no separate box, label or button; the frame has them;
/// * a short period typed into either end (`03.2026`, `1кв2026`, `2026`,
///   [parsePeriodShorthand]) sets the whole period: [onRange];
/// * F4 opens the period window, not the calendar of one date: [onPick];
/// * the «Формат дати» error for the text being typed goes to the frame:
///   [onError];
/// * a short date typed into the end is completed from the start of the period,
///   not from the working period: [reference].
class PeriodPart {
  const PeriodPart({
    required this.start,
    required this.onRange,
    required this.onPick,
    required this.onError,
    this.reference,
  });

  /// `true` for the start of the period (`from`), `false` for its end (`to`).
  final bool start;

  /// The date that completes a short date typed into this end (`15`, `1512`,
  /// `151226`). For the period end it is the start of the period, so `10.2026`,
  /// Tab, `15` gives 01.10–15.10.2026, not the 15th of the working month. It is
  /// read when the date is committed, not when the field is built, because keys
  /// typed right after Tab arrive before the frame that shows the new start.
  /// `null` (or no function) means the working period, as in every date field
  /// ([inputReferenceOf]).
  final DateTime? Function()? reference;
  final ValueChanged<PeriodRange> onRange;
  final VoidCallback onPick;
  final ValueChanged<String?> onError;
}

/// Metadata-driven editor for one [FieldMeta].
///
/// Values use wire representation: decimals as strings, dates `YYYY-MM-DD`,
/// references as ids with the text representation passed separately.
class FieldEditor extends StatelessWidget {
  const FieldEditor({
    super.key,
    required this.meta,
    required this.value,
    required this.onChanged,
    this.repr,
    this.errorText,
    this.org,
    this.readOnly = false,
    this.autofocus = false,
    this.selectOnAutofocus = false,
    this.focusNode,
    this.choice,
    this.dataIn,
    this.options,
    this.disabledOptions,
    this.stateHint,
    this.enumAsRadio = false,
    this.onExplain,
    this.periodPart,
    this.labelAside = false,
  });

  /// The name stands left of the box instead of over it: «Коментар» of a
  /// document in a low window, which keeps its height for the rows.
  final bool labelAside;

  final FieldMeta meta;
  final Object? value;
  final String? repr;
  final FieldChanged onChanged;
  final String? errorText;

  /// Organization used to scope reference pickers.
  final String? org;
  final bool readOnly;
  final bool autofocus;

  /// Whether autofocus selects the text of the field: a value the form suggests
  /// (the name of a new database, the current name to rename), which typing
  /// replaces.
  final bool selectOnAutofocus;
  final FocusNode? focusNode;

  /// Context of the form for the choice parameters of a `ref` / `account`
  /// field. Called when the picker opens, so it sees the form's current
  /// values; the server filters the list by it (`catalog.list {choice}`).
  final ChoiceRequestBuilder? choice;

  /// A filter of a catalog picker by the data of the items
  /// (`catalog.list {dataIn}`), for a field that no server form describes
  /// (the bank account of the budget refund: current accounts only).
  final Map<String, List<Object?>>? dataIn;

  /// The values of an `enum` field offered for this object
  /// (`fieldStates.<field>.options` from the server: the organization profile,
  /// the conditions of the picker the item is created from); `null` means every
  /// value in the metadata. The current value is always shown.
  final List<String>? options;

  /// The values of an `enum` field that are shown but cannot be chosen, each
  /// with the reason (`fieldStates.<field>.disabledOptions` from the server: a
  /// value that needs a permission the user lacks). The option is disabled and
  /// its hint says why.
  final Map<String, String>? disabledOptions;

  /// Why the server set the state of this field, shown under it
  /// (`fieldStates.<field>.hint`: «Змінюється документом «Податковий
  /// статус»» of a read-only field the server computes).
  final String? stateHint;

  /// An `enum` field shows all its values at once, as radio buttons
  /// (`DsRadioGroup`), not as a list: a choice the user should see in full (the
  /// kind of the subject in the setup wizard). The client decides how a field
  /// looks.
  final bool enumAsRadio;

  /// «Пояснення розрахунку» of the value (Shift+F1), set when the value has an
  /// explanation (`fieldStates.<field>.explained` of the saved version). The
  /// field shows «?» inside, at its right edge (a mouse helper outside the Tab
  /// and Enter order), and Shift+F1 in the field calls it. `null` if the value
  /// has none.
  final VoidCallback? onExplain;

  /// Set for a date field that is one end of a period field ([PeriodPart]);
  /// `null` for a standalone field. Only a date field reads it.
  final PeriodPart? periodPart;

  String get label => meta.required ? '${meta.label} *' : meta.label;

  /// The name as the field shows it: without the mark of a required one in the
  /// read view ([DsReadView]), where nothing is entered.
  String labelIn(BuildContext context) =>
      DsReadView.of(context) ? meta.label : label;

  /// Whether the field takes the focus by itself now: it is the [autofocus]
  /// field and the keyboard belongs to the pages (`PageKeyboard.isWithPages`).
  /// A form that a module opens while the user types in its panel waits: its
  /// field gets the focus once the user is back on the page ([_FocusWhenBack]).
  bool autofocusNow(BuildContext context) =>
      autofocus && PageKeyboard.isWithPages(context);

  /// The field's identifier in the semantics tree: `field:<name>`, or
  /// `table:<name>/<row>/field:<name>` in a row of a named `DsFieldRows`.
  String semanticsIdIn(BuildContext context) =>
      DsFieldRowScope.fieldIdOf(context, meta.name) ?? 'field:${meta.name}';

  /// The id of this field's button [what] (`DsFieldButton.id`): the field
  /// address made into one word (`field:date` → `date-calendar`,
  /// `table:cash/0/field:hireDate` → `cash-0-hireDate-calendar`), as unique on
  /// its screen as the field is.
  String buttonIdIn(BuildContext context, String what) {
    final address = semanticsIdIn(context)
        .replaceAll('field:', '')
        .replaceAll('table:', '')
        .replaceAll('/', '-');
    return '$address-$what';
  }

  @override
  Widget build(BuildContext context) {
    // The server computes the value, so there is nothing to enter here: no
    // format hint and no picker. The hint says where the value comes from.
    final ro = readOnly || meta.readOnly || meta.computed;
    // The read view has no input hints: neither under the field nor in it.
    final reading = DsReadView.of(context);
    final editor = switch (meta.kind) {
      FieldKind.bool_ => _BoolEditor(editor: this, readOnly: ro),
      FieldKind.enum_ => _EnumEditor(editor: this, readOnly: ro),
      // A list of accounts: codes in one line, F4 adds one from the chart.
      FieldKind.account when meta.multiple => _AccountListEditor(
        editor: this,
        readOnly: ro,
      ),
      FieldKind.ref ||
      FieldKind.account => _RefEditor(editor: this, readOnly: ro),
      // A catalog item code (`codeOf`: the country of a nonresident, the КЗЕП
      // of a service) uses the reference field, with the item's code as its
      // value. The list under the field searches by the typed text, so «Ірланд»
      // does not stay as plain text.
      FieldKind.string when meta.codeOf != null && !meta.multiple => _RefEditor(
        editor: this,
        readOnly: ro,
      ),
      FieldKind.date => _DateEditor(editor: this, readOnly: ro),
      FieldKind.period => _PeriodEditor(editor: this, readOnly: ro),
      FieldKind.composite => DsCompositeField(
        meta: meta,
        value: value,
        label: labelIn(context),
        errorText: errorText,
        helperText: reading ? null : stateHint,
        readOnly: ro,
        autofocus: autofocusNow(context),
        focusNode: focusNode,
        org: org,
        onChanged: (v) => onChanged(v, null, commit: true),
      ),
      FieldKind.string ||
      FieldKind.text ||
      FieldKind.int_ ||
      FieldKind.decimal ||
      FieldKind.amount ||
      FieldKind.qty ||
      FieldKind.price ||
      FieldKind.rate => _TextEditor(editor: this, readOnly: ro),
      // An analytics block is entered through the fields of its types, which a
      // form puts in its place (`AnalyticsBlocks.expand`). A block left whole
      // shows the names of its values (`<field>$` from the server). The parts
      // of a split row are edited in the «Розподілити…» dialog of the row, and
      // the field reads «розподілено: 3 частини».
      FieldKind.analytics ||
      FieldKind.costAddress ||
      FieldKind.analyticsSplit => _TextEditor(
        editor: FieldEditor(
          meta: FieldMeta(
            name: meta.name,
            label: meta.label,
            kind: FieldKind.string,
            hint: meta.hint,
            required: meta.required,
          ),
          value: repr ?? '',
          onChanged: onChanged,
          errorText: errorText,
          stateHint: stateHint,
          focusNode: focusNode,
          readOnly: true,
        ),
        readOnly: true,
      ),
    };
    // The hint stays inside the field, where it is cut to one line and
    // disappears once a value is typed, so hovering the field shows it in full,
    // even on a filled field. Only the hint is shown, never the value (a
    // password). A finger cannot hover: in the touch mode a field one types
    // into shows the hint by «ⓘ» ([_decoration]), because a long press there
    // selects the text, and the other fields show it on a long press.
    final hint = reading ? null : meta.hint;
    final touch = InputModeScope.of(context) == InputMode.touch;
    Widget field = hint == null || hint.isEmpty
        ? editor
        : Tooltip(
            message: hint,
            triggerMode: touch && _typedIn(meta.kind)
                ? TooltipTriggerMode.manual
                : null,
            child: editor,
          );
    if (onExplain case final explain?) {
      field = _ExplainKeys(onExplain: explain, child: field);
    }
    if (labelAside) {
      // The box says the name itself, so a screen reader hears it once.
      field = Row(
        children: [
          ExcludeSemantics(
            child: Text(
              label,
              style: Theme.of(context).textTheme.bodySmall?.copyWith(
                fontWeight: DsFontWeight.strong,
                color: Theme.of(context).colorScheme.onSurfaceVariant,
              ),
            ),
          ),
          const SizedBox(width: DsSpace.md),
          Expanded(
            child: Semantics(label: label, child: field),
          ),
        ],
      );
    }
    // `field:<name>` in the semantics tree, or
    // `table:<name>/<row>/field:<name>` in a row of a named `DsFieldRows`. A
    // radio group is a separate node around its options.
    final radio = meta.kind == FieldKind.enum_ && enumAsRadio;
    return Semantics(
      identifier: semanticsIdIn(context),
      container: radio,
      explicitChildNodes: radio,
      child: _FocusWhenBack(enabled: autofocus, child: field),
    );
  }
}

/// The autofocus of a field that did not take the focus by itself because the
/// keyboard did not belong to the pages (a panel of a module, `PageKeyboard`).
/// The field gets the focus when the keyboard comes back to the pages and lands
/// on nothing in particular: the navigator of the pages or a scope (Esc in the
/// panel). A field the user picked on the way back keeps it.
///
/// The widget is always in the tree, [enabled] or not, so a field whose
/// autofocus changes keeps its editor.
class _FocusWhenBack extends StatefulWidget {
  const _FocusWhenBack({required this.enabled, required this.child});

  final bool enabled;
  final Widget child;

  @override
  State<_FocusWhenBack> createState() => _FocusWhenBackState();
}

class _FocusWhenBackState extends State<_FocusWhenBack> {
  final _node = FocusNode(
    debugLabel: 'field autofocus',
    canRequestFocus: false,
    skipTraversal: true,
  );
  bool _asked = false;
  bool _waiting = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_asked) return;
    _asked = true;
    if (widget.enabled && !PageKeyboard.isWithPages(context)) {
      _waiting = true;
      FocusManager.instance.addListener(_onFocus);
    }
  }

  void _onFocus() {
    if (!mounted) return;
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null || !PageKeyboard.isWithPages(context)) return;
    final pages = Navigator.maybeOf(context)?.focusNode;
    final own = TypedWhileLoading.routeScopeOf(context);
    final inOwn =
        own != null && (identical(focus, own) || focus.ancestors.contains(own));
    // The focus is back in the pages, but in another one (the panel gave the
    // keyboard back to the journal under the form): the form brings the focus
    // to itself.
    if (!inOwn && !identical(focus, pages)) return;
    _stop();
    // A field the user picked on the way back keeps the focus.
    if (focus is! FocusScopeNode && !identical(focus, pages)) return;
    for (final node in _node.descendants) {
      if (node.canRequestFocus && !node.skipTraversal) {
        node.requestFocus();
        return;
      }
    }
  }

  void _stop() {
    if (!_waiting) return;
    _waiting = false;
    FocusManager.instance.removeListener(_onFocus);
  }

  @override
  void dispose() {
    _stop();
    _node.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: _node,
    canRequestFocus: false,
    skipTraversal: true,
    includeSemantics: false,
    child: widget.child,
  );
}

/// Shift+F1 ([AppCommands.explain]) anywhere in the field opens «Пояснення
/// розрахунку» of its value. The key handling is not a focus stop: the focus
/// stays where it is. F1 alone (the help) and every other key pass on.
class _ExplainKeys extends StatelessWidget {
  const _ExplainKeys({required this.onExplain, required this.child});

  final VoidCallback onExplain;
  final Widget child;

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: (_, event) {
      if (!AppCommands.isExplain(event)) return KeyEventResult.ignored;
      onExplain();
      return KeyEventResult.handled;
    },
    child: child,
  );
}

/// Whether a field of [kind] is a text field (the box [_decoration] draws):
/// not a check box, a list of variants or a composite value.
bool _typedIn(FieldKind kind) =>
    kind != FieldKind.bool_ &&
    kind != FieldKind.enum_ &&
    kind != FieldKind.composite;

/// Today as the business date of the server, not the device clock: `т` and `+`
/// in an empty date field enter it. A short date or month is completed by
/// [inputReferenceOf].
DateTime businessTodayOf(BuildContext context) =>
    Fmt.parseIso(
      ProviderScope.containerOf(
        context,
        listen: false,
      ).read(businessTodayProvider),
    ) ??
    DateTime.now();

/// The year and month that complete a short date or month (`31`, `3112`, `12`).
/// They come from the working period, like the working date of BAS: today if it
/// is in the working period, otherwise the first day of the period. With the
/// working period «Грудень 2026» on 13.11.2026, `31` means 31.12.2026, not a
/// rejected 31 November. `т` and `+` in an empty field still enter today
/// ([businessTodayOf]).
DateTime inputReferenceOf(BuildContext context) {
  final today = businessTodayOf(context);
  final period = ProviderScope.containerOf(
    context,
    listen: false,
  ).read(workingPeriodProvider);
  if (period.year == today.year && period.month == today.month) return today;
  return DateTime(period.year, period.month);
}

/// The working period, the month in the top bar: the period «Робочий період» of
/// a period field ([PeriodPreset.workingPeriod]).
Period workingPeriodOf(BuildContext context) => ProviderScope.containerOf(
  context,
  listen: false,
).read(workingPeriodProvider);

/// The hint of an empty date field: how a date is typed. The frame of a
/// period measures it for the width of an empty start (`DsPeriodRangeField`).
const dateInputHint = 'ДД.ММ.РРРР';

const _dateFormat = 'Формат дати: $dateInputHint';
const _periodFormat = 'Формат місяця: ММ.РРРР';

/// A date or month committed before it was complete (`15112`): the field
/// reverted to its value, and such a prefix is not flagged during typing, so a
/// snack bar says why the typed text is gone.
void _rejected(BuildContext context, String format) =>
    showErrorSnack(context, UserError('$format. Значення не змінено'));

/// Ctrl+S, Ctrl+Enter, Ctrl+P and the Alt+letter commands of a form
/// («Заповнити» is Alt+F) belong to the form and act on the value it holds. So
/// a field with a value still being typed (`221225`, `12.25`, `03.2026` in an
/// empty field) commits it first, then passes the key on to the form (otherwise
/// a month typed into the empty «За місяць» of a payment would not reach Alt+F
/// «Заповнити»). The same applies to the keys of the actions beside parts of a
/// form: Ctrl+Shift+F8 beside the refusal and Alt+Enter beside «Провести»,
/// because the module reads the form as it is.
bool _isFormCommand(KeyEvent event) {
  if (event is! KeyDownEvent) return false;
  final hw = HardwareKeyboard.instance;
  if (hw.isControlPressed || hw.isMetaPressed) {
    final key = event.logicalKey;
    // On a Mac, Ctrl+S, Ctrl+Enter and Ctrl+P take ⌘; Ctrl+Shift+F8 stays on
    // Ctrl.
    return key == LogicalKeyboardKey.f8
        ? hw.isControlPressed
        : AppCommands.primaryHeld && _formCommandKeys.contains(key);
  }
  if (hw.isAltPressed && _isEnter(event.logicalKey)) return true;
  return hw.isAltPressed && _letterKeys.contains(event.logicalKey);
}

bool _isEnter(LogicalKeyboardKey key) =>
    key == LogicalKeyboardKey.enter || key == LogicalKeyboardKey.numpadEnter;

/// Alt+letter: the mnemonics of form commands.
final _letterKeys = {
  for (
    var k = LogicalKeyboardKey.keyA.keyId;
    k <= LogicalKeyboardKey.keyZ.keyId;
    k++
  )
    LogicalKeyboardKey(k),
};

/// Ctrl, Alt or Meta held: the key is a shortcut, not a date key.
bool _hasModifier() {
  final hw = HardwareKeyboard.instance;
  return hw.isControlPressed || hw.isAltPressed || hw.isMetaPressed;
}

final _formCommandKeys = {
  LogicalKeyboardKey.keyS,
  LogicalKeyboardKey.enter,
  LogicalKeyboardKey.numpadEnter,
  LogicalKeyboardKey.keyP,
  LogicalKeyboardKey.f8,
};

InputDecoration _decoration(
  BuildContext context,
  FieldEditor e, {
  required bool readOnly,
  Widget? suffix,
  String? error,
}) {
  // The «?» of a value with an explanation sits after the field's own button
  // (the picker), inside the box, so the field keeps its size.
  final explain = switch (e.onExplain) {
    final run? => ExplainButton.field(field: e.meta.name, onPressed: run),
    null => null,
  };
  // «ⓘ» of the touch mode: the whole hint, which the mouse reads by
  // hovering the field (FieldEditor.build).
  final reading = DsReadView.of(context);
  final hint = reading ? null : e.meta.hint;
  final info =
      hint != null &&
          hint.isNotEmpty &&
          InputModeScope.of(context) == InputMode.touch
      ? DsFieldInfoButton(message: hint)
      : null;
  final trailing = [?suffix, ?info, ?explain];
  final decoration = DsFieldStyle.labelled(
    context,
    e.labelAside ? null : e.labelIn(context),
    InputDecoration(
      helperText: reading ? null : e.stateHint,
      hintText: hint,
      errorText: error ?? e.errorText,
      suffixIcon: switch (trailing) {
        [] => null,
        [final only] => only,
        _ => Row(mainAxisSize: MainAxisSize.min, children: trailing),
      },
    ),
  );
  // An empty required field is highlighted even before a save asks for it (the
  // theme role `fieldRequiredEmpty`).
  final empty = e.value == null || e.value.toString().isEmpty;
  return e.meta.required && empty && !readOnly
      ? DsFieldStyle.requiredEmpty(context, decoration)
      : decoration;
}

/// The box of a field that is not a text field (a read-only reference):
/// the decoration of [_decoration] around [child], as a text field draws
/// it.
Widget _decorated({
  required bool focused,
  required bool empty,
  required InputDecoration decoration,
  required Widget child,
}) => InputDecorator(
  isFocused: focused,
  isEmpty: empty,
  decoration: decoration,
  child: child,
);

/// Moves on from a field on Enter. If the answer to the edit just committed is
/// on its way ([ActionHostState.pending]: `doc.recalculate` of a document
/// form), Enter waits for it first, as the key of an action does
/// (`ActionHostState._afterRefresh`): which field comes next depends on the
/// answer, which may show a field right after this one («Ставка ПДВ авансу»
/// once «Сума» exceeds the debt of the contract) or hide the next one. Moving
/// on immediately would skip past the field the answer shows, or lose the
/// keyboard in a field it hides.
///
/// The keyboard stays in [from] meanwhile; typed input waits
/// ([TypedWhileLoading.openingWhile]) and goes into the field that Enter lands
/// on. No digit typed after Enter goes into the field Enter left. An answer
/// slower than [TypedWhileLoading.settle] (a slow server), or an error, is not
/// waited for any longer: the keyboard moves on according to the states the
/// form has, only then is the held input delivered to the next field, and the
/// late answer moves nothing («16 700 ⏎», a pause, «7» must not give 167 007 in
/// «Сума»). If a click took the keyboard elsewhere meanwhile, that was the
/// user's choice, and it stays there.
///
/// Enter moves on immediately when no answer is on its way (a catalog card, a
/// dialog), or when it is among keys typed earlier and now being replayed
/// ([TypedWhileLoading.replaying]: the keys after it already go to the
/// successor of this field, in their order).
void enterNext(BuildContext context, FocusNode from) {
  final refresh = ActionHost.maybeOf(context)?.pending;
  if (refresh == null || TypedWhileLoading.replaying) {
    from.nextFocus();
    return;
  }
  Future<void> moveOn() async {
    try {
      await refresh.timeout(TypedWhileLoading.settle);
    } on Object {
      // No answer in time: on by the states the form has (see above); an error
      // of the recalculation the form shows itself.
    }
    await WidgetsBinding.instance.endOfFrame;
    if (from.context != null && from.hasFocus) from.nextFocus();
  }

  TypedWhileLoading.openingWhile(moveOn(), inField: true);
}

/// Why a field the user types into does not change: the reason for its state
/// from the server ([stateHint], `fieldStates`), else the hint of the field (a
/// computed one says where it is filled in: «Заповнюється з основного рядка
/// таблиці «Види діяльності»…»), else that it is view-only.
String readOnlyReason(FieldMeta meta, String? stateHint) {
  for (final text in [stateHint, meta.hint]) {
    if (text != null && text.trim().isNotEmpty) {
      return '«${meta.label}» тут не змінюється: ${text.trim()}';
    }
  }
  return '«${meta.label}» — лише для перегляду';
}
