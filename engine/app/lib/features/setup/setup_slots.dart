import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/json.dart';
import '../../core/models/meta.dart';
import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';
import 'setup_logic.dart';

/// The parts of modules in the wizard «Нове підприємство»:
/// `setupPart.add(SetupPart(step, …))` from `<x>_contributions.dart`. The
/// wizard reads [setupPartsOf] and imports no module.
const setupPart = Slot<SetupPart>('setup.part');

/// The parts the [modules] add to the wizard, in the order of the modules
/// (`lib/modules.dart`) and, in a module, of its list.
SetupParts setupPartsOf(ActiveModules modules) =>
    SetupParts(modules.of(setupPart));

/// A line of «Перевірте дані» on «Підсумок»: [id] names the pair in the
/// semantics tree (`status:setup-summary.<id>`).
typedef SetupSummaryRow = ({String id, String label, String value});

/// Where the wizard goes after the organization is created, and what it says
/// ([SetupPart.afterCreate]).
typedef SetupNext = ({String message, String location});

/// Something to set up after the wizard ([SetupTips]): [label] is what
/// («Гіг-спеціалісти»), [text] how and where, [location] the screen «Відкрити»
/// leads to; [id] names its button `setup-next-<id>`.
typedef SetupTip = ({String id, String label, String text, String location});

/// A «Що налаштувати …» hint that the wizard result shows once the organization
/// is created ([SetupPart.nextSteps]): what the wizard has no step for and the
/// accountant enters afterwards (no new steps in the wizard). [id] names the
/// group `status:setup-result-next.<id>`.
typedef SetupTips = ({String id, String title, List<SetupTip> tips});

/// A bank account that an older draft keeps in a field of a part
/// ([SetupPart.oldBankAccounts]): its IBAN and the kind of the bank accounts
/// table row it becomes.
typedef SetupBankAccount = ({String iban, String kind});

/// What a part draws its fields with: the editors of the wizard, so the
/// fields of a module look, take the keyboard and go into the draft as
/// those of the core.
abstract interface class SetupPartContext {
  /// The context of the wizard and its [ref].
  BuildContext get context;
  WidgetRef get ref;

  /// The draft the fields edit.
  SetupDraft get draft;

  /// The draft [fields] on the core form: a field's name is its path in the
  /// draft (`vat.ipn`); [live] is the message shown under a field now.
  Widget form(List<FieldMeta> fields, {Map<String, String?> live});

  /// A note under the fields.
  Widget note(String text);

  /// [children] in a row that wraps.
  Widget fields(List<Widget> children);

  /// An amount at draft path [path] in a box [width] wide; [hint] says what the
  /// amount is and where it comes from (a metadata field hint worded for the
  /// draft).
  Widget amount(String path, String label, {double width, String? hint});

  /// The rows of the balance [tab] (`balances.<tab>`): Ins adds a row with
  /// [init], Del removes one, Enter goes from the last cell to the next row.
  Widget rows(
    BalanceTab tab,
    List<Widget> Function(JsonMap row) cells,
    JsonMap Function() init, {
    String? note,
  });

  /// A text box of a [row] of the table [path]; [amount] marks an amount.
  Widget rowText(
    String path,
    JsonMap row,
    String field,
    String label,
    double width, {
    bool amount,
  });

  /// A date of a [row] of the table [path].
  Widget rowDate(
    String path,
    JsonMap row,
    String field,
    String label,
    double width,
  );

  /// The tabs of «Залишки» shown for the draft, in their order.
  List<BalanceTab> get balanceTabs;
}

/// A «Залишки» tab that a part adds: when it is shown ([shown]), its body
/// ([build]) and, for a table of rows `balances.<tab>`, its row checks
/// ([control]), what goes to `draft.balances.<tab>` of `org.create` ([request])
/// and the name of a row in a message ([rowName]). The checks and the request
/// take their place among those of the core tabs by [BalanceTab.order]. The row
/// entries are the server's (`setup.preview`): a part computes none.
final class SetupBalanceTab {
  const SetupBalanceTab(
    this.tab, {
    required this.shown,
    required this.build,
    this.header,
    this.control,
    this.request,
    this.rowName,
  });

  final BalanceTab tab;
  final bool Function(SetupDraft d) shown;
  final Widget Function(SetupPartContext ctx) build;

  /// A line under the title of «Залишки» while the tab is shown.
  final Widget Function(SetupPartContext ctx)? header;

  /// The warnings and errors of the rows ([balanceRowChecks]): what the
  /// server does not check of them before the creation.
  final StepCheck Function(SetupDraft d)? control;
  final Object? Function(SetupDraft d)? request;
  final Object? Function(JsonMap row)? rowName;
}

/// What one module adds to one step of the wizard ([step]). A part of a core
/// step adds its checks, summary lines and balance tabs; a part with a [body]
/// is a separate step («ПДВ» of `vat`), shown when [shown] says so. Any part
/// may keep draft fields ([defaults], [normalize]), answer what the core asks
/// of it ([vatPayer]), offer the taxes it seeds ([taxes]) and add its values to
/// `org.create` ([organization], [policy], [modules]). Every function takes the
/// draft; none of them names another module.
final class SetupPart {
  const SetupPart(
    this.step, {
    this.body,
    this.shown,
    this.defaults,
    this.oldBankAccounts,
    this.retiredFields = const [],
    this.normalize,
    this.vatPayer,
    this.check,
    this.summary,
    this.tabs = const [],
    this.taxes = const [],
    this.organization,
    this.policy,
    this.modules,
    this.fieldOfPath,
    this.lockDeferred,
    this.afterCreate,
    this.nextSteps,
    this.created = const {},
  });

  /// The step the part belongs to: a core step ([SetupStep.core]) or the part's
  /// own.
  final SetupStep step;

  /// The fields of the part's own [step].
  final Widget Function(SetupPartContext ctx)? body;

  /// Whether the part's own [step] is asked for the draft (default: always).
  final bool Function(SetupDraft d)? shown;

  /// The values a new draft starts with, put in the place of [step].
  final JsonMap? defaults;

  /// The bank accounts of an older draft in the part's fields.
  final List<SetupBankAccount> Function(SetupDraft d)? oldBankAccounts;

  /// The paths of fields that an older draft may have but the part no longer
  /// does: they are removed when the draft is read.
  final List<String> retiredFields;

  /// Keeps the part's answers consistent after a change.
  final void Function(SetupDraft d)? normalize;

  /// Whether the organization is a VAT payer: the core decides by it whether to
  /// show the VAT of advances and of balance parties.
  final bool Function(SetupDraft d)? vatPayer;

  /// The problems the part finds on [step], after the core ones.
  final StepCheck Function(SetupDraft d)? check;

  /// The «Перевірте дані» lines in the place of [step].
  final List<SetupSummaryRow> Function(SetupDraft d)? summary;

  /// The tabs of «Залишки».
  final List<SetupBalanceTab> tabs;

  /// The taxes of the catalog «Податки» the module seeds, offered on the tab
  /// «Податки» of «Залишки» after those of the engine ([coreWizardTaxes]).
  final List<WizardTax> taxes;

  /// The `draft.organization` keys of `org.create`: after the requisites,
  /// before the tax system.
  final JsonMap Function(SetupDraft d)? organization;

  /// The keys of `draft.policy` of a legal entity: after the cost accounts,
  /// before the profit tax.
  final JsonMap Function(SetupDraft d)? policy;

  /// The parts of `draft.modules` (by the code of a module of the server).
  final JsonMap Function(SetupDraft d)? modules;

  /// Where the field of an error path of `org.create` (the names after
  /// `draft.`) is entered, when the path is the part's.
  final SetupFieldRef? Function(List<SetupPathPart> path, SetupDraft d)?
  fieldOfPath;

  /// Why the wizard does not set the period lock on the balances date although
  /// «Початок обліку» asks for it, and when the lock is set; `null` if nothing
  /// stops it.
  final String? Function(SetupDraft d)? lockDeferred;

  /// Where the wizard goes after the organization is created; `null` means the
  /// dashboard, as without the part.
  final SetupNext? Function(SetupDraft d)? afterCreate;

  /// What to set up after the wizard for the draft (the hint in the wizard
  /// result, [SetupTips]); `null` if there is nothing to add.
  final SetupTips? Function(SetupDraft d)? nextSteps;

  /// The names for the objects of the module's types that `org.create` reports
  /// as created (`created[].type`), where the metadata label does not say
  /// enough.
  final Map<String, String> created;
}

/// The module parts in the wizard, merged: the steps, the tabs and what the
/// core asks of them, in module order.
final class SetupParts {
  SetupParts(Iterable<SetupPart> parts) : all = List.unmodifiable(parts);

  /// No parts: the wizard of the core only.
  static final none = SetupParts(const []);

  final List<SetupPart> all;

  /// The parts of [step], in their order.
  Iterable<SetupPart> at(SetupStep step) =>
      all.where((p) => identical(p.step, step));

  /// The part that is the [step] step itself; `null` for a core step.
  SetupPart? ownStep(SetupStep step) =>
      all.where((p) => identical(p.step, step) && p.body != null).firstOrNull;

  /// Every step, the core ones and the parts' own, by [SetupStep.order] (the
  /// core first among equals).
  List<SetupStep> get steps => byOrder([
    for (final s in SetupStep.core) (s.order, s),
    for (final p in all)
      if (p.body != null) (p.step.order, p.step),
  ]);

  /// The tabs of «Залишки» of the parts.
  List<SetupBalanceTab> get tabs => [for (final p in all) ...p.tabs];

  /// The part's tab for [tab]; `null` for a core tab.
  SetupBalanceTab? tab(BalanceTab tab) =>
      tabs.where((t) => identical(t.tab, tab)).firstOrNull;

  /// Whether a part says the organization of [d] is a VAT payer.
  bool vatPayer(SetupDraft d) => all.any((p) => p.vatPayer?.call(d) ?? false);
}

/// The values of [items] by their order, stably: among equal orders the one
/// listed first goes first.
List<T> byOrder<T>(List<(int, T)> items) {
  final indexed = [for (final (i, e) in items.indexed) (e.$1, i, e.$2)];
  indexed.sort(
    (a, b) => a.$1 != b.$1 ? a.$1.compareTo(b.$1) : a.$2.compareTo(b.$2),
  );
  return [for (final e in indexed) e.$3];
}
