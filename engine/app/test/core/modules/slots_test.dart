import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/modules/slot.dart';
import 'package:oblik/features/catalogs/catalog_slots.dart';
import 'package:oblik/features/dashboard/dashboard_slots.dart';
import 'package:oblik/features/documents/document_slots.dart';
import 'package:oblik/features/regforms/regform_slots.dart';
import 'package:oblik/features/reports/report_slots.dart';
import 'package:oblik/features/sections/section_slots.dart';
import 'package:oblik/features/setup/setup_slots.dart';

/// The seven slots of the generic screens: each is declared by its host, next to it, and named
/// after it; no two share a name.
void main() {
  final slots = <Slot<Object>, String>{
    documentForm: 'documents',
    catalogCard: 'catalogs',
    processorScreen: 'sections',
    dashboardPanel: 'dashboard',
    regformPanel: 'regforms',
    reportViewer: 'reports',
    setupPart: 'setup',
  };

  test('every slot is named after its host', () {
    for (final MapEntry(key: slot, value: host) in slots.entries) {
      expect(slot.name, startsWith('$host.'), reason: '$slot');
    }
  });

  test('no two slots share a name', () {
    final names = [for (final s in slots.keys) s.name];
    expect(names.toSet(), hasLength(slots.length));
  });
}
