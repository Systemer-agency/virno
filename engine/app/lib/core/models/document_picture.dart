import '../ui/ds/icons/glass_icon/glass_icon.dart';
import '../ui/ds/tokens/ds_sections.dart';
import 'sections.dart' show pictureOfKind;

/// The picture of a document of the [type] («trade.sales_invoice»): its own one
/// for the documents met every day, else the picture of the section its module
/// works for.
GlassIconData documentPicture(String type) =>
    _own[type] ??
    (type.startsWith(_incomingVat)
        ? GlassIcons.docVatIn
        : pictureOfKind(_modules[type.split('.').first] ?? DsSectionKind.desk));

const _incomingVat = 'vat.incoming_';

final _own = <String, GlassIconData>{
  'trade.customer_invoice': GlassIcons.docInvoice,
  'trade.sales_invoice': GlassIcons.docSale,
  'trade.transport_note': GlassIcons.docSale,
  'trade.purchase_receipt': GlassIcons.docGoodsIn,
  'trade.supplier_return': GlassIcons.purchases,
  'trade.purchase_adjustment': GlassIcons.purchases,
  'trade.additional_costs': GlassIcons.purchases,
  'trade.customs_declaration': GlassIcons.purchases,
  'cash.bank_receipt': GlassIcons.docBankIn,
  'cash.bank_payment': GlassIcons.docBankOut,
  'cash.receipt': GlassIcons.docCash,
  'cash.expense': GlassIcons.docCash,
  'cash.advance_report': GlassIcons.docCash,
  'cash.currency_purchase': GlassIcons.currency,
  'cash.currency_sale': GlassIcons.currency,
  'payroll.salary_payment': GlassIcons.docPayout,
  'payroll.salary_advance': GlassIcons.docPayout,
  'month_closing': GlassIcons.closing,
};

const _modules = <String, DsSectionKind>{
  'trade': DsSectionKind.sales,
  'retail': DsSectionKind.sales,
  'inventory': DsSectionKind.stock,
  'consignment': DsSectionKind.stock,
  'production': DsSectionKind.stock,
  'fuel': DsSectionKind.stock,
  'cash': DsSectionKind.bank,
  'finance': DsSectionKind.bank,
  'assets': DsSectionKind.assets,
  'hr': DsSectionKind.people,
  'payroll': DsSectionKind.payroll,
  'vat': DsSectionKind.vat,
  'localtax': DsSectionKind.localTaxes,
  'statements': DsSectionKind.reports,
  'fop': DsSectionKind.reports,
  'closing': DsSectionKind.closing,
};
