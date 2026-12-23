import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/json.dart';
import '../../../core/models/meta.dart';
import '../../../core/models/server_enums.g.dart';
import '../../../core/providers.dart';
import '../../../core/ui/ds/ds.dart';
import '../../setup/setup_logic.dart';
import '../../setup/setup_slots.dart';

/// The «Дохід з початку року» tab of «Залишки»: a single tax payer who starts
/// accounting after 1 January enters the income of the year before that start
/// and the tax of the last return (`draft.modules.fop.opening`, «Вступні дані
/// єдиного податку»). The account balances do not hold this data.
const fopOpeningTab = BalanceTab(
  'fopOpening',
  'Дохід з початку року',
  order: 85,
  notInAccounts: true,
);

/// The draft path of the single tax opening data.
const fopOpeningPath = 'fopOpening';

/// The type of the document «Вступні дані єдиного податку»: its fields
/// give the labels and the hints of the tab (`meta.documentTypes`).
const fopOpeningType = 'fop.opening';

/// The name of the `fop.opening` document that the wizard posts (the income and
/// the tax since the start of the year), as the menu and the journal show it,
/// and where the menu has it. The wizard's texts name it, so they follow the
/// server.
const fopOpeningDocument = 'Вступні дані єдиного податку';
const fopOpeningMenuPath = 'Звітність → $fopOpeningDocument';

/// The taxes of the catalog «Податки» the module seeds
/// (`mod-fop/src/model/taxes.rs`), offered on the tab «Податки» of
/// «Залишки»: the single tax only to its payers, ПДФО ФОП only on the
/// general system.
const fopWizardTaxes = <WizardTax>[
  WizardTax(
    'single_tax_legal',
    'Єдиний податок з юридичних осіб',
    kinds: {OrgKind.legal},
    applies: paysSingleTax,
  ),
  WizardTax(
    'single_tax_fop',
    'Єдиний податок з фізичних осіб',
    kinds: {OrgKind.fop},
    applies: paysSingleTax,
  ),
  WizardTax(
    'military_levy_fop',
    'Військовий збір ФОП — платника єдиного податку',
    kinds: {OrgKind.fop},
  ),
  WizardTax('esv_self', 'ЄСВ за себе (ФОП)', kinds: {OrgKind.fop}),
  WizardTax(
    'pdfo_fop',
    'ПДФО ФОП (загальна система)',
    kinds: {OrgKind.fop},
    applies: onGeneralSystem,
  ),
];

/// The parts of the module `fop` in the wizard: the single tax of
/// `draft.modules.fop`, the tab «Дохід з початку року» of «Залишки» and the
/// taxes the module seeds.
final fopSetupParts = <SetupPart>[
  SetupPart(
    SetupStep.balances,
    tabs: const [
      SetupBalanceTab(fopOpeningTab, shown: asksFopOpening, build: _fopOpening),
    ],
    taxes: fopWizardTaxes,
    summary: (d) => [
      // Shows what the limit and the return start from, and where the
      // difference in the balances goes.
      if (fopOpeningSummary(d) case final s?)
        (id: 'fopOpening', label: 'Дохід з початку року', value: s),
    ],
    modules: (d) => {
      if (paysSingleTax(d))
        'fop': {
          'taxSystem': d.taxSystem,
          if (d.orgTaxSystem == OrgTaxSystem.single3)
            'singleTaxRate': d.str('tax.singleTaxRate'),
          // The state registration within the accounting: the status begins at
          // it (the reason «Державна реєстрація»).
          'registrationDate': ?d.registrationDate,
          'opening': ?fopOpeningRequest(d),
          // The server takes the kinds of activity of its status from
          // `organization.activities`, the main one first (a single source).
        },
    },
    fieldOfPath: _fieldOfPath,
  ),
];

/// The fields of `draft.modules.fop` of an `org.create` error path: «Вступні
/// дані єдиного податку» are entered on the balances, the kinds of
/// activity on «Реквізити», the rest on «Система оподаткування».
SetupFieldRef? _fieldOfPath(List<SetupPathPart> path, SetupDraft d) {
  if (path.length < 2 || path[0].name != 'modules' || path[1].name != 'fop') {
    return null;
  }
  final sub = path.length > 2 ? path[2] : (name: '', index: null);
  return switch (sub.name) {
    'opening' => (step: SetupStep.balances, field: null),
    'kveds' => (
      step: SetupStep.requisites,
      field: setupTableCell(activitiesTable, sub.index, 'kved'),
    ),
    final name => (
      step: SetupStep.tax,
      field: switch (name) {
        'singleTaxRate' => 'tax.singleTaxRate',
        'registrationDate' => registrationDatePath,
        _ => null,
      },
    ),
  };
}

/// The quarters of the year that have income before the start of accounting:
/// those that ended before it and the one it starts within (from that quarter's
/// second month on). Empty when accounting starts on 1 January or no start is
/// chosen: then there is nothing to enter.
List<int> fopOpeningQuarters(SetupDraft d) {
  final start = d.startPeriod;
  if (start == null || start.month == 1) return const [];
  final q = (start.month - 1) ~/ 3 + 1;
  final firstOfQuarter = start.month == (q - 1) * 3 + 1;
  return [for (var i = 1; i <= (firstOfQuarter ? q - 1 : q); i++) i];
}

/// Whether the wizard asks for the year's income before the start: for a single
/// tax payer whose accounting starts after 1 January.
bool asksFopOpening(SetupDraft d) =>
    paysSingleTax(d) && fopOpeningQuarters(d).isNotEmpty;

/// `draft.modules.fop.opening` (`mod-fop` wizard step): the income by quarters
/// at the group's rate and at 15 %, and the single tax and military levy of the
/// last return; `null` if nothing is entered.
JsonMap? fopOpeningRequest(SetupDraft d) {
  if (!asksFopOpening(d)) return null;
  // Sends the values as entered: a typed 0 («no income that quarter») is sent,
  // an empty field is not.
  final quarters = <JsonMap>[
    for (final q in fopOpeningQuarters(d))
      if ((
            draftEntered(d.get('$fopOpeningPath.q$q.income')),
            draftEntered(d.get('$fopOpeningPath.q$q.incomeExcess')),
          )
          case (final income, final excess)
          when income != null || excess != null)
        {'quarter': '$q', 'income': ?income, 'incomeExcess': ?excess},
  ];
  final tax = draftEntered(d.get('$fopOpeningPath.singleTax'));
  final levy = draftEntered(d.get('$fopOpeningPath.militaryLevy'));
  if (quarters.isEmpty && tax == null && levy == null) return null;
  return {'quarters': quarters, 'singleTax': ?tax, 'militaryLevy': ?levy};
}

/// The «Дохід з початку року» summary line for a single tax payer who starts
/// accounting after 1 January (the limit and the return depend on it); `null`
/// when the wizard does not ask for it. The values are read as
/// [fopOpeningRequest] sends them: a typed 0 is a value of the document, not
/// «не введено».
String? fopOpeningSummary(SetupDraft d) {
  if (!asksFopOpening(d)) return null;
  final group3 = d.orgTaxSystem == OrgTaxSystem.single3;
  final parts = <String>[];
  for (final q in fopOpeningQuarters(d)) {
    final income = draftEntered(d.get('$fopOpeningPath.q$q.income'));
    final excess = draftEntered(d.get('$fopOpeningPath.q$q.incomeExcess'));
    if (income == null && excess == null) continue;
    parts.add(
      '$q квартал ${Fmt.amount(income ?? '0')}'
      '${excess == null ? '' : ' (за підвищеною ставкою ${Fmt.amount(excess)})'}',
    );
  }
  final tax = draftEntered(d.get('$fopOpeningPath.singleTax'));
  final levy = draftEntered(d.get('$fopOpeningPath.militaryLevy'));
  if (group3 && (tax != null || levy != null)) {
    parts.add(
      'з декларації за попередній період: ЄП ${Fmt.amount(tax ?? '0')}, '
      'ВЗ ${Fmt.amount(levy ?? '0')}',
    );
  }
  if (parts.isEmpty) {
    return 'не введено: ліміт доходу й декларація рахуватимуть дохід лише з '
        '${Fmt.date(d.str('start.date'))}, доки не буде документа '
        '«$fopOpeningDocument» (вкладка «Дохід з початку року» кроку '
        '«Залишки»)';
  }
  return '${parts.join('; ')} — документ «$fopOpeningDocument»';
}

/// «Дохід з початку року»: the income of the quarters before the start of
/// accounting and the tax of the last return, which make up the document
/// «Вступні дані єдиного податку» that the wizard posts on the first day of
/// accounting (п. 291.4, 294.1, 296.3 ПКУ). The labels and hints of the amounts
/// are those of the document's fields (`fop.opening`), worded for the draft's
/// organization (`FieldMeta.wordings`): a legal entity on the single tax reads
/// its return J0103509 and the double rate, a ФОП of the 3rd group F0103309 and
/// the rate of 15 %, a ФОП of groups 1–2 the limit of its group. The tax of the
/// last return is asked of those the fields apply to (`FieldMeta.applies`).
Widget _fopOpening(SetupPartContext ctx) {
  final d = ctx.draft;
  const p = fopOpeningPath;
  final meta = ctx.ref.watch(documentTypeProvider(fopOpeningType)).value;
  final quarters = meta?.table('quarters');
  final flags = d.profileFacts;
  FieldMeta? worded(FieldMeta? f) =>
      f == null || !f.appliesTo(flags) ? null : f.wordedFor(flags);
  Widget amount(String path, FieldMeta f, double width) =>
      ctx.amount(path, f.label, width: width, hint: f.hint);
  final income = worded(quarters?.field('income'));
  final excess = worded(quarters?.field('incomeExcess'));
  final carried = [
    for (final name in const ['singleTax', 'militaryLevy'])
      if (worded(meta?.field(name)) case final f?) amount('$p.$name', f, 300),
  ];
  return ListView(
    key: const Key('setup-fop-opening'),
    padding: const EdgeInsets.only(top: 12),
    children: [
      ctx.note(
        'Облік у програмі починається з ${Fmt.date(d.str('start.date'))}. '
        'Ліміт доходу — за календарний рік (п. 291.4 ПКУ): внесіть дохід з '
        '1 січня до початку обліку. Майстер проведе документ '
        '«$fopOpeningDocument»; змінити — $fopOpeningMenuPath.',
      ),
      const SizedBox(height: 8),
      for (final q in fopOpeningQuarters(d))
        Padding(
          padding: const EdgeInsets.only(bottom: DsSpace.md),
          child: ctx.fields([
            SizedBox(
              width: 110,
              child: Padding(
                padding: const EdgeInsets.only(top: DsSpace.md),
                child: Text('$q квартал'),
              ),
            ),
            if (income != null) amount('$p.q$q.income', income, 240),
            if (excess != null) amount('$p.q$q.incomeExcess', excess, 240),
          ]),
        ),
      if (carried.isNotEmpty) ...[
        const SizedBox(height: 8),
        ctx.fields(carried),
      ],
    ],
  );
}
