// Inventory: walks the header of every document type of the model with Enter.
//
// An empty list field that may stay empty must not take two Enter (the first
// opening the list) where every other field takes one; «Відсоток оплати за
// стажем» of a sick leave did, and in the browser it was a trap. The fixture
// `test/support/meta/document_types.json` is the server's `meta.documentTypes`
// (132 types; the test reads the fields of the header and their standard
// requisites). For each type, the header of a new document («Номер», «Дата» and
// the fields of the type, as the form of a document lays them out) is walked by
// Enter from its first field: every Enter goes on to the next field of the
// grid; only an empty required reference or list (also one required by its
// `requiredWhen` over the values typed so far) takes a second Enter (the first
// one opens its list, as the standard says), and a multi-line text takes Enter
// as a new line (Tab leaves it). No field is a stop that the next Enter does
// not leave, and the walk reaches every field one can type into.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/analytics_block.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/form_builder/form_builder.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fixtures.dart';

/// The types of the fixture.
List<DocumentTypeMeta> _types() => [
  for (final t in asJsonList(
    jsonDecode(
      File('test/support/meta/document_types.json').readAsStringSync(),
    ),
  ))
    DocumentTypeMeta.fromJson(asJsonMap(t)),
];

/// The header of a document form: «Номер», «Дата», then the fields of the type
/// without the standard requisites (the shell's organization, «Коментар» under
/// the table parts), laid out as `document_header.dart` does, with a block
/// «Аналітика» or «Адреса витрат» as the fields of its types
/// (`AnalyticsBlocks.expand`; the fixture has no types of the organization: an
/// address is its account). Only the fields one can type into or choose: a
/// read-only field has no input in the test's desktop mode (on the web its
/// input moves on like any other).
List<FieldMeta> _header(DocumentTypeMeta meta) {
  const standard = {'number', 'date', 'org', 'comment'};
  final roles = {for (final f in meta.standardFields) ?f.role};
  return [
    ?meta.fieldByRole(FieldRole.number),
    ?meta.fieldByRole(FieldRole.date),
    for (final f in AnalyticsBlocks.none.expand(meta.fields))
      if (!standard.contains(f.name) &&
          (f.role == null || !roles.contains(f.role)) &&
          _editable(f))
        f,
  ];
}

/// A field Enter stops in and one can type into or choose: not computed,
/// not read-only.
bool _editable(FieldMeta f) =>
    !f.computed && !f.readOnly && !f.service && !f.hidden;

/// A field the first Enter opens the list of while it is empty.
bool _opensList(FieldMeta f, JsonMap values) =>
    f.isRequiredIn(values) &&
    (f.kind == FieldKind.ref ||
        f.kind == FieldKind.account ||
        f.kind == FieldKind.enum_);

void main() {
  final types = _types();

  test('the fixture is the model of the server: every type, its header', () {
    expect(types.length, greaterThanOrEqualTo(100));
    expect(types.map((t) => t.code), contains('payroll.sick_leave'));
  });

  testWidgets('Enter goes from every field of the header of every document '
      'type to the next one; no field holds it', (tester) async {
    final traps = <String>[];
    final skipped = <String>[];
    for (final meta in types) {
      final fields = _header(meta);
      if (fields.isEmpty) continue;
      final values = <String, Object?>{};
      await pumpHost(
        tester,
        StatefulBuilder(
          builder: (context, setState) => Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 1200,
              child: SingleChildScrollView(
                child: FormBuilder(
                  key: ValueKey(meta.code),
                  fields: fields,
                  values: values,
                  onChanged: (name, value, {repr, required commit}) =>
                      setState(() => values[name] = value),
                ),
              ),
            ),
          ),
        ),
        rpc: standardRpc(),
      );
      final screen = ScreenHarness(tester);
      final form = screen.first(FormBuilderHarness.kind);
      final order = form.fieldNames;
      final byName = {for (final f in fields) f.name: f};
      final stops = [
        for (final n in order)
          if (byName[n] case final f? when _editable(f)) n,
      ];
      if (stops.isEmpty) continue;
      await form.field(stops.first).focus();
      final visited = <String>[stops.first];
      // The fields a choice brings in are walked too.
      for (var i = 0; i < 2 * fields.length + 2; i++) {
        final here = screen.focusedFieldName;
        if (here == null || here == stops.last) break;
        // A multi-line text takes Enter as a new line, so Tab leaves it.
        if (byName[here]?.kind == FieldKind.text) {
          await screen.keys.tab();
        } else {
          await screen.keys.enterAsTheBrowser();
        }
        if (screen.focusedFieldName == here &&
            _opensList(byName[here]!, values) &&
            values[here] == null) {
          await screen.keys.enterAsTheBrowser();
        }
        final now = screen.focusedFieldName;
        if (now == here) {
          traps.add('${meta.code}.$here');
          break;
        }
        if (now == null) break;
        visited.add(now);
      }
      for (final s in stops) {
        if (!visited.contains(s) &&
            !traps.any((t) => t.startsWith('${meta.code}.'))) {
          skipped.add('${meta.code}.$s');
        }
      }
    }
    expect(traps, isEmpty, reason: 'Enter stays in these fields');
    expect(skipped, isEmpty, reason: 'Enter passes these fields by');
  });
}
