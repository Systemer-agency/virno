// Pins what the real client modules add to the document form (`documentForm`),
// in the order the form shows it: the order of `lib/modules.dart`, with the
// parts each addition has. A new or moved addition, or a change in the order of
// the modules, shows up here first.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/documents/document_extensions.dart';
import 'package:oblik/features/documents/document_slots.dart';
import 'package:oblik/modules.dart';

/// The parts [e] has, in the order of [DocumentExtension].
String _parts(DocumentExtension e) => [
  if (e.actions != null) 'actions',
  if (e.statusBanner != null) 'statusBanner',
  if (e.banner != null) 'banner',
  if (e.wrap != null) 'wrap',
  if (e.menu != null) 'menu',
].join('+');

void main() {
  test('the additions of the modules to the document form', () {
    final found = [
      for (final m in clientModules)
        for (final c in m.contributes)
          if (identical(c.slot, documentForm))
            '${m.code} ${c.code ?? '*'} ${_parts(c.value as DocumentExtension)}',
    ];
    expect(found, [
      'regforms * menu',
      // The filing state of a declaration document.
      'regforms * statusBanner',
      'trade trade.debt_offset actions',
      'vat * statusBanner',
      'vat vat.correction banner',
      'payroll payroll.salary_payment actions',
      'finance finance.lease_recognition banner',
      'fuel fuel.waybill wrap',
    ]);
  });
}
