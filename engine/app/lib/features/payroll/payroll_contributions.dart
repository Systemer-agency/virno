import '../../core/models/models.dart';
import '../../core/modules/slot.dart';
import '../../core/ui/actions/app_action.dart';
import '../../core/ui/ds/ds.dart';
import '../documents/document_extensions.dart';
import '../documents/document_slots.dart';
import '../setup/setup_slots.dart';
import 'bank_register_dialog/bank_register_dialog.dart';
import 'payroll_api.dart';
import 'payroll_setup/payroll_setup.dart';

/// What the client module `payroll` of `payroll/` adds to the slots of the
/// generic screens (`payroll_module.dart`).
final payrollContributions = <Contribution>[
  for (final type in const [salaryPaymentDoc, 'payroll.salary_advance'])
    documentPicture.on(type, GlassIcons.docPayout),
  // Adds the «Зарплата» tab to the balances of «Нове підприємство».
  for (final part in payrollSetupParts) setupPart.add(part),
  // «Реєстр для банку…» of a payment through the bank.
  documentForm.on(
    salaryPaymentDoc,
    DocumentExtension(actions: bankRegisterActions),
  ),
];

/// «Реєстр для банку…» of a «Виплата зарплати» through the bank: the salary
/// project register file. It carries what the printed register prints, so it is
/// available when printing is (the «Друк» right on the payment, otherwise the
/// server's reason).
List<AppAction> bankRegisterActions(DocumentFormContext ctx) =>
    bankRegisterActionsOf(ctx.doc, () => _bankRegister(ctx));

/// The action of [bankRegisterActions] for [doc]: none for a payment out
/// of a cash desk.
List<AppAction> bankRegisterActionsOf(
  Document doc,
  Future<String?> Function() run,
) {
  if (doc.header['method'] != SalaryPaymentMethod.bank.wire) return const [];
  final available = doc.availableActions;
  return [
    AppAction(
      id: 'bankRegister',
      label: 'Реєстр для банку…',
      icon: DsIcons.bank,
      hint: 'Файл реєстру зарплатного проєкту (CSV) для клієнт-банку',
      enabled: available.isEnabled('print'),
      disabledReason: available.reasonOf('print'),
      run: run,
    ),
  ];
}

/// A new or changed payment is saved first, so the file has what the form
/// shows; a read-only one is exported as it is.
Future<String?> _bankRegister(DocumentFormContext ctx) async {
  if (!ctx.readOnly && !await ctx.ensureSaved()) return null;
  final doc = ctx.editor.doc;
  final id = doc?.id;
  final context = ctx.context;
  if (doc == null || id == null || !context.mounted) return null;
  return showBankRegisterDialog(context, doc: id, org: doc.org);
}
