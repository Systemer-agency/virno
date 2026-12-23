import 'package:material_ui/material_ui.dart';

import '../../../core/format/decimal.dart';
import '../../../core/models/meta.dart';
import '../../../core/models/server_enums.g.dart';
import '../../settings/settings_page/accounting_policy_card/accounting_policy_card.dart'
    show policyOptionsProvider;
import '../../setup/setup_fields.dart';
import '../../setup/setup_logic.dart';
import '../../setup/setup_slots.dart';

/// The step «ПДВ» of the wizard «Нове підприємство»: after «Система
/// оподаткування», before «Облікова політика».
const vatSetupStep = SetupStep('vat', 'ПДВ', order: 40);

/// The «ПДВ» tab of «Залишки»: ΣНакл and the share of taxable supplies in the
/// previous year. They make no entries but go to `draft.modules.vat`.
const vatBalanceTab = BalanceTab('sea', 'ПДВ', order: 75);

/// The draft path of «ПН і РК реєструють через M.E.Doc» (the option
/// `policy.vat.erpnExternal` of the server).
const erpnExternalPath = 'policy.vat.erpnExternal';

/// The parts of the module `vat` in the wizard: the step «ПДВ», the warning
/// of «Дата початку обліку», the tab «ПДВ» of «Залишки».
final vatSetupParts = <SetupPart>[
  SetupPart(
    vatSetupStep,
    shown: vatStepAsked,
    body: _vatStep,
    defaults: const {
      'vat': {'vatPayer': false},
    },
    oldBankAccounts: (d) => [
      (iban: d.str('vat.seaIban'), kind: BankAccountKind.vat.wire),
    ],
    retiredFields: const ['vat.seaIban'],
    normalize: _normalize,
    vatPayer: (d) => d.flag('vat.vatPayer'),
    check: _checkVatStep,
    summary: (d) => [
      (id: 'vatPayer', label: 'Платник ПДВ', value: d.vatPayer ? 'так' : 'ні'),
      if (d.vatPayer) (id: 'ipn', label: 'ІПН', value: d.str('vat.ipn')),
    ],
    organization: (d) => {
      'vatPayer': d.vatPayer,
      if (d.vatPayer) 'ipn': _opt(d, 'vat.ipn'),
    },
    // `policy.vat.erpnExternal` of the VAT section
    policy: (d) => {
      if (d.vatPayer && d.flag(erpnExternalPath)) 'vat': {'erpnExternal': true},
    },
    modules: (d) => {
      if (d.vatPayer)
        'vat': {
          'registrationDate': _opt(d, 'vat.registrationDate'),
          // Sends ΣНакл as entered: a typed 0 is sent too.
          'seaBalance': draftEntered(d.get('balances.sea.sigmaNakl')),
          if (Decimal.tryParse(d.str('balances.sea.previousYearShare'))
              case final share?)
            'previousYearShare': share.normalize().toString(),
        }..removeWhere((_, v) => v == null),
    },
    fieldOfPath: _fieldOfPath,
  ),
  SetupPart(SetupStep.start, check: _checkStart),
  SetupPart(
    SetupStep.balances,
    tabs: [
      SetupBalanceTab(vatBalanceTab, shown: (d) => d.vatPayer, build: _seaTab),
    ],
    check: _checkShare,
  ),
];

String? _opt(SetupDraft d, String path) {
  final v = d.str(path).trim();
  return v.isEmpty ? null : v;
}

/// Whether the «ПДВ» step has anything to ask (one fact, one source). On a
/// system where the VAT status is chosen (the general one), it asks whether the
/// organization is a VAT payer. On the 3rd group the rate has already answered
/// that (п. 293.3 ПКУ): for the rate of a payer the step asks for the ІПН and
/// the registration date, and for the rate of a non-payer there is no step.
/// Organizations on the other systems are not VAT payers. Which system lets the
/// user choose the VAT status and what a rate implies are rules of the server
/// (`setup.taxOption.list`: `vatChoice`, `rates[].vatPayer`).
bool vatStepAsked(SetupDraft d) {
  final system = d.taxSystemOption;
  if (system == null) {
    // While the system's rules are not known, the general system (the default
    // of the organization) asks, and a rate answers by its code.
    return d.rateVatPayer ??
        (d.taxSystem == OrgTaxSystem.general.wire || d.taxSystem.isEmpty);
  }
  return system.vatChoice || (d.rateVatPayer ?? false);
}

/// On the single tax the VAT status follows from the system and the rate (a
/// server rule, `setup.taxOption.list`): one fact, one source, so it is not
/// asked again.
void _normalize(SetupDraft d) {
  if (d.rateVatPayer case final payer?) {
    d.set('vat.vatPayer', payer);
  } else if (d.taxSystemOption case final s? when !s.vatChoice) {
    d.set('vat.vatPayer', false);
  }
}

StepCheck _checkVatStep(SetupDraft d) {
  final errors = <String>[];
  if (d.vatPayer) {
    final ipn = d.str('vat.ipn').trim();
    final len = d.isFop ? 10 : 12;
    if (!RegExp('^\\d{$len}\$').hasMatch(ipn)) {
      errors.add('ІПН платника ПДВ має містити $len цифр');
    }
    if (d.str('vat.registrationDate').isEmpty) {
      errors.add('Вкажіть дату реєстрації платником ПДВ');
    }
  }
  return StepCheck(errors: errors);
}

StepCheck _checkStart(SetupDraft d) {
  final p = d.startPeriod;
  final reg = d.str('vat.registrationDate');
  return StepCheck(
    warnings: [
      if (p != null &&
          d.vatPayer &&
          reg.isNotEmpty &&
          reg.compareTo(p.toIso) > 0)
        'Дата реєстрації платником ПДВ пізніша за місяць початку обліку',
    ],
  );
}

StepCheck _checkShare(SetupDraft d) {
  if (!d.vatPayer) return const StepCheck();
  final share = previousYearShareProblem(
    d.str('balances.sea.previousYearShare'),
  );
  return StepCheck(errors: [if (share != null) 'ПДВ: $share']);
}

/// The problem with the share of taxable supplies in the previous year typed on
/// the «ПДВ» tab of the balances (п. 199.2 ПКУ): it must be a percentage from 0
/// to 100 with at most two decimals, as `policy.set` checks; `null` when it is
/// empty or valid.
String? previousYearShareProblem(String text) {
  if (text.trim().isEmpty) return null;
  final v = Decimal.tryParse(text);
  if (v == null || v.isNegative || v > Decimal.fromInt(100)) {
    return 'частка оподатковуваних операцій — від 0 до 100 %';
  }
  if (v.normalize().scale > 2) {
    return 'частку оподатковуваних операцій вводять з точністю до двох '
        'знаків після коми';
  }
  return null;
}

/// The VAT fields that an `org.create` error path points to:
/// * `draft.organization.vatPayer` on the 3rd group → «Система оподаткування»,
///   the rate (it decides the VAT status); otherwise «ПДВ»;
/// * `draft.organization.ipn`, `draft.modules.vat.registrationDate` → «ПДВ» (on
///   the 3rd group at 5 % there is no such step: «Система оподаткування»);
/// * ΣНакл and the share of the previous year → «Залишки», the «ПДВ» tab.
SetupFieldRef? _fieldOfPath(List<SetupPathPart> path, SetupDraft d) {
  final step = vatStepAsked(d) ? vatSetupStep : SetupStep.tax;
  final name = path.first.name;
  final field = path.length > 1 ? path[1].name : '';
  final sub = path.length > 2 ? path[2].name : '';
  if (name == 'organization' && field == 'vatPayer') {
    return d.taxSystem == OrgTaxSystem.single3.wire
        ? (step: SetupStep.tax, field: 'tax.singleTaxRate')
        : (step: vatSetupStep, field: 'vat.vatPayer');
  }
  if (name == 'organization' && field == 'ipn') {
    return (step: step, field: 'vat.ipn');
  }
  if (name == 'modules' && field == 'vat') {
    // ΣНакл and the share of the previous year are entered on the «ПДВ»
    // tab of the balances
    if (sub == 'seaBalance' || sub == 'previousYearShare') {
      return (step: SetupStep.balances, field: null);
    }
    return (
      step: step,
      field: sub == 'registrationDate' ? 'vat.registrationDate' : null,
    );
  }
  return null;
}

/// The «ПДВ» step, shown only when it has something to ask ([vatStepAsked]): on
/// the general system it asks whether the organization is a VAT payer; on the
/// 3rd group at 3 % the rate already says it is, and the step asks for the ІПН
/// and the date.
Widget _vatStep(SetupPartContext ctx) {
  final d = ctx.draft;
  final general = d.taxSystem == OrgTaxSystem.general.wire;
  final erpn = d.vatPayer ? _erpnOption(ctx) : null;
  return Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      if (!general)
        ctx.note(
          'Ставка єдиного податку 3 % — для платника ПДВ (пп. 1 п. 293.3 ПКУ): '
          'вкажіть ІПН і дату реєстрації. Обов\'язкова реєстрація за обсягом '
          'понад 1 млн грн на платників єдиного податку 1–3 груп не '
          'поширюється (п. 181.1 ПКУ), реєстрація добровільна (п. 182.1).',
        ),
      ctx.form([
        if (general)
          setupFlagField(
            'vat.vatPayer',
            'Платник ПДВ',
            hint:
                'Реєстрація обов\'язкова, якщо загальна сума оподатковуваних '
                'операцій за останні 12 календарних місяців перевищила 1 млн '
                'грн без ПДВ (п. 181.1 ПКУ); добровільна — п. 182.1 ПКУ.',
          ),
        if (d.vatPayer) ...[
          // Uses the card's label and hint for the kind of the draft: 10 digits
          // for a ФОП, 12 for a legal entity.
          setupTextField(
            'vat.ipn',
            d.orgLabel('ipn', 'ІПН платника ПДВ'),
            required: true,
            hint: d.orgField('ipn')?.hint,
            semantic: FieldSemantic.ipn,
          ),
          setupDateField(
            'vat.registrationDate',
            'Дата реєстрації платником ПДВ',
            required: true,
          ),
        ],
      ]),
      // «ПН і РК реєструють через M.E.Doc», an option of the policy's VAT
      // section, is asked here with the rest of the VAT, not only at the bottom
      // of the settings after the start.
      if (erpn case final option?)
        ctx.form([
          FieldMeta(
            name: erpnExternalPath,
            label: option.label,
            kind: FieldKind.bool_,
            hint:
                option.hint ??
                'Податкові накладні й розрахунки коригування реєструють у '
                    'ЄРПН через M.E.Doc чи іншу програму: chekchek готує '
                    'XML, а номер і дату реєстрації вносять з квитанції.',
          ),
        ]),
      if (d.vatPayer)
        ctx.note(
          'Рахунок у системі електронного адміністрування ПДВ (СЕА) додайте '
          'в таблицю «Банківські рахунки» кроку «Реквізити» з видом '
          '«Електронний рахунок у СЕА ПДВ».',
        ),
    ],
  );
}

/// The option «who registers the tax invoices in ЄРПН» of the policy's VAT
/// section (`meta.policyOptions`, `vat.erpnExternal`); `null` if the server
/// publishes none.
FieldMeta? _erpnOption(SetupPartContext ctx) {
  final options = ctx.ref.watch(policyOptionsProvider).value ?? const [];
  return options
      .where((o) => o.module == 'vat' && o.field.name == 'erpnExternal')
      .firstOrNull
      ?.field;
}

/// The tab «ПДВ» of «Залишки»: ΣНакл, then the share of the taxable supplies
/// of the previous year.
Widget _seaTab(SetupPartContext ctx) => ListView(
  padding: const EdgeInsets.only(top: 12),
  children: [
    ctx.amount(
      'balances.sea.sigmaNakl',
      'Реєстраційна сума ΣНакл на дату залишків, грн',
      width: 360,
    ),
    ctx.note(
      'Без проводки: значення з електронного кабінету платника ПДВ '
      'для контролю реєстрації податкових накладних (ПКУ ст. 200¹).',
    ),
    const SizedBox(height: 16),
    _shareField(ctx),
  ],
);

/// The share of taxable supplies in the previous year (0–100, two decimals); a
/// problem is shown immediately ([previousYearShareProblem]).
Widget _shareField(SetupPartContext ctx) {
  final d = ctx.draft;
  const path = 'balances.sea.previousYearShare';
  final problem = previousYearShareProblem(d.str(path));
  final year = switch (d.startPeriod) {
    final p? => '${p.year - 1}',
    null => 'попереднього',
  };
  return ctx.form(
    [
      FieldMeta(
        name: path,
        label: 'Частка оподатковуваних операцій за попередній рік, %',
        kind: FieldKind.decimal,
        semantic: FieldSemantic.percent,
        hint:
            'Для придбань, що використовуються частково в оподатковуваних '
            'операціях (ПКУ ст. 199, п. 199.2): частка оподатковуваних '
            'постачань у загальному обсязі постачань $year року '
            'з попередньої програми. Майстер запише її в облікову політику '
            '(розділ «ПДВ»), там її можна змінити. Порожньо — частку '
            'рахуватимуть за п. 199.3; 100 % — неоподатковуваних операцій '
            'не було.',
      ),
    ],
    live: {
      path: problem == null
          ? null
          : '${problem[0].toUpperCase()}${problem.substring(1)}',
    },
  );
}
