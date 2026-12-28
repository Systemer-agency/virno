// The closed lists the server declares inline (a field of a type of the model,
// a parameter or a result of a method) that the client tells apart by code. The
// server does not name them yet, so the client names them here, and the
// generator takes their codes from the document like those of a named schema: a
// code the server renames or removes is an analyzer error at every use. The
// generation fails when the document no longer has such a place (the server
// moved it, so update the entry) and when the list there is a named schema (the
// server names it now, so remove the entry and use the generated named enum).
library;

/// An inline closed list: [what] it is (the doc comment of the enum), [at]
/// where the document declares it and [also] other places that must declare the
/// same codes (the client uses the enum for them too; when they diverge, the
/// generation fails).
///
/// A place is one of
/// - `<schema> <path>`: a property of a schema of `components.schemas`
///   (`catalog:organization data.kind`, `doc:hr.time_sheet header.mode`,
///   `AuthErrorData kind`);
/// - `param <method> <name> [<path>]`: a parameter of a method;
/// - `result <method> [<path>]`: the result of a method.
///
/// A path is property names separated by dots; `name[]` steps into the items of
/// a list. A `$ref` is followed (to a part of the compaction, `enum:kind-3`), a
/// nullable value counts as its schema, and a property of one branch of a union
/// counts as that branch's.
typedef InlineEnum = ({String what, String at, List<String> also});

/// The inline lists the client names, by Dart name.
const inlineEnums = <String, InlineEnum>{
  'ApiModuleDetail': (
    what:
        'How much of a module `api.module` gives: a summary or the full page.',
    at: 'param api.module detail',
    also: [],
  ),
  'ApiSchemaPurpose': (
    what: 'What a schema of a type is asked for (`api.schema`).',
    at: 'param api.schema purpose',
    also: [],
  ),
  'AuditActorKind': (
    what: 'Who did an operation of the audit journal.',
    at: 'AuditUser kind',
    also: ['param audit.operation.list actorKind'],
  ),
  'AuditKind': (
    what: 'A group of operations of the audit journal.',
    at: 'param audit.operation.list kinds []',
    also: [],
  ),
  'AuthErrorKind': (
    what: 'Why the server refused the session (the data of the error of authentication).',
    at: 'AuthErrorData kind',
    also: [],
  ),
  'BankAccountKind': (
    what: 'Kind of a bank account of the organization.',
    at: 'catalog:bank_account data.kind',
    also: [],
  ),
  'BankPaymentsExportFormat': (
    what: 'Format of the file of payments for the bank.',
    at: 'param cash.bankPayments.export format',
    also: [],
  ),
  'BugReportSource': (
    what: 'Who sends a bug report.',
    at: 'param bug.report source',
    also: [],
  ),
  'BusyKind': (
    what: 'Why the base is busy (the data of the error «зайнято»).',
    at: 'BusyErrorData kind',
    also: [],
  ),
  'CashBalanceKind': (
    what: 'Kind of a cash balance: a cash desk or a bank account.',
    at: 'OrgSetupDraft balances.cash[].kind',
    also: ['doc:opening_balance tables.cash[].kind', 'register:cash kind'],
  ),
  'CatalogVersionAction': (
    what: 'What a version of a catalog item did.',
    at: 'result catalog.version.list [].action',
    also: [],
  ),
  'ClosingPlanGoalParam': (
    what: 'The goal of a plan of the closing asked for.',
    at: 'param closing.plan.get goal',
    also: ['param closing.plan.step goal'],
  ),
  'ContractFinKind': (
    what: 'Financial kind of a contract (a loan, an aid, a deposit, a lease).',
    at: 'catalog:contract data.finKind',
    also: ['result finance.contractState.get kind'],
  ),
  'CounterpartyKind': (
    what: 'Kind of a counterparty.',
    at: 'catalog:counterparty data.kind',
    also: [],
  ),
  'DataCodeKind': (
    what: 'Kind of a code of the data table of a VAT payer.',
    at: 'VatDataCode kind',
    also: [],
  ),
  'DiagnosticLinkKind': (
    what: 'What a link of a diagnostic or of a cell of a report opens.',
    at: 'DiagnosticLink kind',
    also: [],
  ),
  'DiiaCityAnnualKind': (
    what: 'Kind of the annual report of a resident of Дія Сіті.',
    at: 'report:payroll.diia_city_annual kind',
    also: [],
  ),
  'DocVersionAction': (
    what: 'What a version of a document did.',
    at: 'DocVersionRow action',
    also: [],
  ),
  'EmploymentType': (
    what: 'Type of employment of an employee.',
    at: 'catalog:employee data.employmentType',
    also: [],
  ),
  'HelpPart': (
    what: 'Part of the help: the features or the book.',
    at: 'param help.page.list part',
    also: ['param help.search part'],
  ),
  'HelperRole': (
    what: 'Who speaks in a message of the conversation with the helper.',
    at: 'param helper.reply messages [].role',
    also: [],
  ),
  'MigrationUpdate': (
    what: 'What an import does with the fields of an existing card.',
    at: 'param migration.import options update',
    also: ['param migration.preview options update'],
  ),
  'OrgKind': (
    what: 'Kind of an organization: a legal entity or a ФОП.',
    at: 'catalog:organization data.kind',
    also: ['OrgSetupDraft kind', 'param setup.profileDefault.get kind'],
  ),
  'OrgTaxSystem': (
    what: 'Tax system of an organization.',
    at: 'catalog:organization data.taxSystem',
    also: ['param setup.profileDefault.get taxSystem'],
  ),
  'PriceVatMode': (
    what: 'How the prices of a trade document carry VAT.',
    at: 'doc:trade.sales_invoice header.vatMode',
    also: [
      'doc:trade.customer_invoice header.vatMode',
      'doc:trade.customer_return header.vatMode',
      'doc:trade.sales_adjustment header.vatMode',
      'doc:trade.purchase_receipt header.vatMode',
      'doc:trade.supplier_return header.vatMode',
    ],
  ),
  'ProfitTaxPeriod': (
    what: 'Tax period of the profit tax: a quarter or a year.',
    at: 'result profitTax.regime.get period',
    also: ['result profitTax.regime.get policyPeriod'],
  ),
  'PromptTransport': (
    what: 'Transport of the prompt of an agent.',
    at: 'param api.prompt transport',
    also: [],
  ),
  'RegformFieldTypeKind': (
    what: 'How a value of a field of a form is written (the kind of its type by the XSD).',
    at: 'RegformFieldType kind',
    also: [],
  ),
  'RegformsExportScope': (
    what: 'Which documents of a register to export.',
    at: 'param regforms.documents.export scope',
    also: [],
  ),
  'ReportVariantAction': (
    what: 'What a version of a report variant did.',
    at: 'ReportVariantVersion action',
    also: [],
  ),
  'ReportingFramework': (
    what: 'Framework of the financial statements of an organization.',
    at: 'catalog:organization data.reportingFramework',
    also: ['param statements.package.get framework'],
  ),
  'ReturnState': (
    what: 'State of a return: original, new or clarifying.',
    at: 'VatFiledReturn state',
    also: ['param regforms.export state', 'VatFiledInfo state'],
  ),
  'SearchItemKind': (
    what: 'Kind of a found item of `api.search`.',
    at: 'SearchItem kind',
    also: ['param api.search kinds []'],
  ),
  'ServerJournalAction': (
    what: 'An action of the server journal.',
    at: 'JournalRow action',
    also: [],
  ),
  'SessionEndReason': (
    what: 'Why the server ended the session.',
    at: 'AuthErrorData reason',
    also: [],
  ),
  'SettingsTab': (
    what: 'Tab of the settings a target opens.',
    at: 'Target tab',
    also: [],
  ),
  'SalaryPaymentMethod': (
    what: 'How the salary is paid: through the bank or from the cash desk.',
    at: 'doc:payroll.salary_payment header.method',
    also: [],
  ),
  'SignalCostAsked': (
    what: 'Which signals of a section `review.signal.list` counts: the light ones only or all.',
    at: 'param review.signal.list cost',
    also: [],
  ),
  'StaffScheduleKind': (
    what: 'Kind of a staff schedule: a full one or a change.',
    at: 'doc:hr.staff_schedule header.kind',
    also: [],
  ),
  'StatementsApprovalStatus': (
    what: 'Status of an approval of the statements.',
    at: 'param statements.approval.setStatus status',
    also: [],
  ),
  'TargetKind': (
    what: 'Kind of a target of the interface (a screen as data).',
    at: 'Target kind',
    also: [],
  ),
  'TaxAdjustmentKind': (
    what: 'Kind of a розрахунок коригування.',
    at: 'doc:vat.tax_adjustment header.kind',
    also: [],
  ),
  'TaxStatusSystem': (
    what: 'Tax system of the document «Податковий статус».',
    at: 'doc:tax_status header.system',
    also: [],
  ),
  'TaxStatusVatRate': (
    what: 'Rate of the single tax by VAT of the document «Податковий статус».',
    at: 'doc:tax_status header.rate',
    also: [],
  ),
  'TimeCodeGroup': (
    what: 'Group of a code of time.',
    at: 'catalog:hr.time_code data.group',
    also: [],
  ),
  'TimeSheetMode': (
    what: 'Mode of a timesheet: the full one or the deviations.',
    at: 'doc:hr.time_sheet header.mode',
    also: [],
  ),
  'VatCarryMode': (
    what: 'How a VAT correction carries to the following periods.',
    at: 'doc:vat.correction header.carryMode',
    also: ['result vat.correctionPlan.get carryMode'],
  ),
  'VatCorrectionAction': (
    what: 'What a plan of a VAT correction does.',
    at: 'result vat.correctionPlan.get action',
    also: [],
  ),
  'VatErpnReceiptAction': (
    what: 'What was done with a tax invoice in the ЄРПН.',
    at: 'VatErpnReceipt action',
    also: [],
  ),
  'VatFiledStatus': (
    what: 'Status of a filed return in the register.',
    at: 'VatFiledReturn status',
    also: ['param regforms.submission.list status'],
  ),
  'WaybillNormPart': (
    what: 'Part of the norm of a waybill.',
    at: 'doc:fuel.waybill tables.normCalc[].part',
    also: [],
  ),
  'WaybillRouteKind': (
    what: 'Kind of a segment of the route of a waybill.',
    at: 'doc:fuel.waybill tables.routes[].kind',
    also: [
      'doc:fuel.waybill tables.normCalc[].kind',
      'param fuel.norm.calculate routes [].kind',
    ],
  ),
};
