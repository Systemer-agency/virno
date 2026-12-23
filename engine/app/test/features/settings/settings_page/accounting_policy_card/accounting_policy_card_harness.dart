// Drives «Облікова політика» (`accounting_policy_card.dart`): the options built
// from `meta.policyOptions` with the clauses of the order, the requisites of
// the order, «Діє з», «Записати політику» and «Друк наказу».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/accounting_policy_card/accounting_policy_card.dart';

import '../../../../harness_core/harness.dart';

/// `AccountingPolicyCard`.
class AccountingPolicyCardHarness extends Harness {
  AccountingPolicyCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AccountingPolicyCardHarness>(
    'облікова політика',
    _isCard,
    AccountingPolicyCardHarness.new,
  );

  static bool _isCard(Widget w) => w is AccountingPolicyCard;

  /// The sections of the policy with clauses (`policy-modules`).
  WidgetHarness get modules =>
      byKey(WidgetHarness.kind, const Key('policy-modules'));

  /// The details of the order (`policy-order`).
  WidgetHarness get orderRequisites =>
      byKey(WidgetHarness.kind, const Key('policy-order'));

  /// Option [name] of [module], within [group] if given
  /// (`policy-<module>.<group>.<name>`, `policy-<module>.<name>`).
  FieldHarness option(String module, String name, {String? group}) =>
      byKey(FieldHarness.kind, ValueKey('policy-${_id(module, name, group)}'));

  static String _id(String module, String name, String? group) =>
      group == null ? '$module.$name' : '$module.$group.$name';

  /// The table option [name] of [module] (and [group]): its rows of the
  /// parts, «Додати рядок (Ins)».
  DsFieldRowsHarness table(String module, String name, {String? group}) =>
      byKey(
        WidgetHarness.kind,
        ValueKey('policy-${_id(module, name, group)}'),
      ).first(DsFieldRowsHarness.kind);

  /// The text box of the part [part] (from 0) of the row [row] of the table
  /// option [name].
  TextFieldHarness tableCell(
    String module,
    String name,
    int row,
    int part, {
    String? group,
  }) => table(module, name, group: group).textField(row, part);

  /// The caption above the options of class [wire] (`ELEMENT`, `TAX_CHOICE`,
  /// `ORG_SETTING`) in section [module] (`policy-class-<module>-<CLASS>`),
  /// shown when the section has options of more than one class.
  WidgetHarness classCaption(String module, String wire) =>
      byKey(WidgetHarness.kind, Key('policy-class-$module-$wire'));

  /// The options of section [module], top to bottom, by their ids
  /// (`policy-<id>`).
  List<String> optionIds(String module) => [
    for (final e
        in modules
            .inside(
              find.byWidgetPredicate(
                (w) =>
                    w.key is ValueKey<String> &&
                    (w.key! as ValueKey<String>).value.startsWith(
                      'policy-$module.',
                    ),
              ),
            )
            .evaluate())
      (e.widget.key! as ValueKey<String>).value.substring('policy-'.length),
  ];

  /// The error of loading the policy or its options, with «Повторити».
  ErrorPanelHarness get loadError => first(ErrorPanelHarness.kind);

  /// «Діє з».
  FieldHarness get validFrom =>
      byKey(FieldHarness.kind, const ValueKey('policy-validFrom'));

  /// The titles of the sections, top down («1. Основні положення»).
  List<String> get sectionTitles => [
    for (final t in modules.all(SectionTitleHarness.kind)) t.text,
  ];

  /// The line under the option: the number of its clause and its norm
  /// (`status:policy-clause.<module>.<name>`).
  WidgetHarness clause(String module, String name, {String? group}) => byId(
    WidgetHarness.kind,
    'status:policy-clause.${_id(module, name, group)}',
  );

  /// The tooltips under the option's clause line: what its statuses mean, for
  /// the mouse.
  List<String> clauseTooltips(String module, String name) => [
    for (final t in clause(module, name).all(WidgetHarness.ofType<Tooltip>()))
      t.widgetAs<Tooltip>().message ?? '',
  ];

  /// The statuses of the option's clause («не звірено», «у наказ не входить»).
  List<String> clauseStatuses(String module, String name) => [
    for (final p in clause(module, name).all(StatusPillHarness.kind)) p.label,
  ];

  /// What the order adds to the chosen value of the option
  /// (`status:policy-note.<module>.<name>`).
  WidgetHarness note(String module, String name, {String? group}) => byId(
    WidgetHarness.kind,
    'status:policy-note.${_id(module, name, group)}',
  );

  /// The icon of the option's note, which shows its tone.
  IconData? noteIcon(String module, String name, {String? group}) => note(
    module,
    name,
    group: group,
  ).first(WidgetHarness.ofType<Icon>()).widgetAs<Icon>().icon;

  /// Notice [index] of the order report (`policy-notices`).
  NoticeBannerHarness notice(int index) => byKey(
    ServerNoticesHarness.kind,
    const Key('policy-notices'),
  ).banners[index];

  /// The rejection of the order report (`policy-order-error`).
  NoticeBannerHarness get orderError =>
      byKey(NoticeBannerHarness.kind, const Key('policy-order-error'));

  /// «Повторити» on [orderError], which requests the order again.
  ButtonHarness get orderRetry =>
      byKey(ButtonHarness.kind, const Key('policy-order-retry'));

  /// The new-edition hint (`policy-new-edition`).
  NoticeBannerHarness get newEditionHint =>
      byKey(NoticeBannerHarness.kind, const Key('policy-new-edition'));

  /// The warnings from the last save (`policy-saved-warnings`).
  ServerNoticesHarness get savedWarnings =>
      byKey(ServerNoticesHarness.kind, const Key('policy-saved-warnings'));

  /// «Записати політику (Ctrl+S)» (the action `save`).
  ButtonHarness get saveButton => button(const Key('action-save'));

  /// «Друк наказу (Ctrl+P)» (the action `printOrder`).
  ButtonHarness get printButton => button(const Key('action-printOrder'));

  /// «Скасувати зміни».
  ButtonHarness get discardButton => button(const Key('policy-discard'));

  /// The line shown while a save is in progress («Перераховуємо облік з …»),
  /// blank when there is none or it is not seen yet.
  String get savingLine {
    final delay = first(DsLoadingDelayHarness.kind);
    return delay.exists && delay.isShown ? _line('policy-saving') : '';
  }

  /// The line of the edition in force («Чинна редакція з …»), blank while the
  /// save line takes its place.
  String get inForceLine => _line('policy-in-force');

  String _line(String key) {
    final found = inside(find.byKey(Key(key))).evaluate();
    if (found.isEmpty) return '';
    return (found.single.widget as Text).data ?? '';
  }

  /// Clicks «Записати політику» and does not wait for the answer.
  Future<void> startSave() async {
    await saveButton.ensureVisible();
    await saveButton.tapWithoutSettle();
    await pump();
  }

  /// Scrolls to «Записати політику» and clicks it.
  Future<void> save() async {
    await saveButton.ensureVisible();
    await saveButton.tap();
  }
}
