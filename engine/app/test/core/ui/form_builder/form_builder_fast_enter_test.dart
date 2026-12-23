// Tests pressing Enter through the header of a document without pauses («жодна
// набрана цифра не губиться»; the browser driver of the sessions types the same
// way live).
//
// A fast typist presses Enter again before the frame after the previous press.
// Enter in a field that is not a text field (a check box, a list) may open a
// page, so the key door (`core/ui/typed_ahead.dart`) holds the keys after it
// for a few frames and passes them on to the next field. A key the client
// handled never reaches the text input of the browser (the web engine stops
// it), and a text field moves on by the action of that input. So without
// handling this, an Enter the door passed on to a text field would do nothing,
// and the next Enter would go to the field it should have left: in a new sick
// leave «Номер листка» after «Причина», «Дата початку» after «Самоізоляція»,
// and «Страховий стаж, повних місяців» after the check box «Страховий стаж
// менше 6 місяців» would each take two Enter, and «Коментар» typed fast would
// land in «Номер (квитанція) заяви-розрахунку». The test walks the header of
// every document type of the model this way.
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/analytics_block.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/form_builder/form_builder.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fixtures.dart';

/// The types of `meta.documentTypes` of the server (the fixture of
/// form_builder_enter_inventory_test.dart).
List<DocumentTypeMeta> _types() => [
  for (final t in asJsonList(
    jsonDecode(
      File('test/support/meta/document_types.json').readAsStringSync(),
    ),
  ))
    DocumentTypeMeta.fromJson(asJsonMap(t)),
];

/// The header of a new document as its form lays it out («Номер», «Дата», the
/// fields of the type, a block of analytics as the fields of its types by
/// `AnalyticsBlocks.expand`), keeping only the fields Enter stops in once: not
/// an empty required reference or list (its first Enter opens the list) and not
/// a multi-line text (Enter is a new line there).
List<FieldMeta> _header(DocumentTypeMeta meta) {
  const standard = {'number', 'date', 'org', 'comment'};
  final roles = {for (final f in meta.standardFields) ?f.role};
  bool once(FieldMeta f) =>
      !f.computed &&
      !f.readOnly &&
      !f.service &&
      !f.hidden &&
      f.kind != FieldKind.text &&
      !(f.required &&
          (f.kind == FieldKind.ref ||
              f.kind == FieldKind.account ||
              f.kind == FieldKind.enum_));
  return [
    for (final f in [
      ?meta.fieldByRole(FieldRole.number),
      ?meta.fieldByRole(FieldRole.date),
    ])
      if (once(f)) f,
    for (final f in AnalyticsBlocks.none.expand(meta.fields))
      if (!standard.contains(f.name) &&
          (f.role == null || !roles.contains(f.role)) &&
          once(f))
        f,
  ];
}

/// Puts [fields] in a form as wide as the document form, with values changed as
/// the user changes them.
Future<FormBuilderHarness> _pumpForm(
  WidgetTester tester,
  String code,
  List<FieldMeta> fields,
) async {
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
              key: ValueKey(code),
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
  // Turns on the key door, as every client start does.
  TypedWhileLoading.watch();
  return ScreenHarness(tester).first(FormBuilderHarness.kind);
}

void main() {
  final types = _types();

  // The web as a real browser behaves: the browser's text input is the field's
  // own, so the field leaves Enter to it (`keepEnterKey`), and an Enter the
  // door passed on never reaches it.
  for (final web in [false, true]) {
    testWidgets('${web ? 'web' : 'desktop'}: a new sick leave: Enter after '
        'Enter with no frame between, from «Причина» on, and after Space on '
        'the check box — every Enter is one field on', (tester) async {
      if (web) {
        refKeepsTypedKeys = true;
        addTearDown(() => refKeepsTypedKeys = kIsWeb);
        final hasFocus = browserTextFieldHasFocus;
        browserTextFieldHasFocus = () => true;
        addTearDown(() => browserTextFieldHasFocus = hasFocus);
      }
      final meta = types.firstWhere((t) => t.code == 'payroll.sick_leave');
      final fields = _header(meta);
      final form = await _pumpForm(tester, meta.code, fields);
      final screen = ScreenHarness(tester);
      final order = form.fieldNames.where(fields.map((f) => f.name).contains);
      final stops = order.toList();
      // «Причина» (a list), «Номер листка», «ЕЛН сформовано» (a date),
      // «Продовження», «Самоізоляція…» (check boxes), «Дата початку»…
      final from = stops.indexOf('cause');
      final box = stops.indexOf('shortTenure');
      expect([from, box], everyElement(greaterThanOrEqualTo(0)));
      await form.field('cause').focus();
      await screen.keys.entersAsTheBrowserAtOnce(box - from);
      expect(
        screen.focusedFieldName,
        'shortTenure',
        reason:
            'від «Причини» до прапорця — ${box - from} Enter: ${stops.sublist(from, box + 1)}',
      );
      // Space toggles the check box; Enter follows immediately and moves on.
      await screen.keys.space();
      await screen.keys.entersAsTheBrowserAtOnce(stops.length - 1 - box);
      expect(
        screen.focusedFieldName,
        stops.last,
        reason: 'від прапорця до останнього поля шапки: ${stops.sublist(box)}',
      );
    });
  }

  // Types immediately after such an Enter (as in a live run in a tab with no
  // semantics tree). The first character the door passed on to the text field
  // never reached the browser's text input, and a field that waited a task for
  // the browser to type it would find that the next key, not held, had changed
  // the text meanwhile, and lose the first one: «ЛН-778899» would become
  // «Н-778899», and «45» would become «5».
  for (final mode in ['desktop', 'web, semantics off', 'web, semantics on']) {
    testWidgets('$mode: a new sick leave: what is typed at once after Enter '
        'in «Причина» and after Space and Enter on the check box goes in '
        'whole, into the next field', (tester) async {
      if (mode != 'desktop') {
        refKeepsTypedKeys = true;
        addTearDown(() => refKeepsTypedKeys = kIsWeb);
        final hasFocus = browserTextFieldHasFocus;
        // With semantics off, the page's text input is the field's immediately;
        // with semantics on, the engine moves the DOM focus to it with a later
        // frame.
        final plain = mode == 'web, semantics off';
        browserTextFieldHasFocus = () => plain;
        addTearDown(() => browserTextFieldHasFocus = hasFocus);
      }
      final meta = types.firstWhere((t) => t.code == 'payroll.sick_leave');
      final fields = _header(meta);
      final form = await _pumpForm(tester, meta.code, fields);
      final screen = ScreenHarness(tester);
      final stops = form.fieldNames
          .where(fields.map((f) => f.name).contains)
          .toList();
      final cause = stops.indexOf('cause');
      final box = stops.indexOf('shortTenure');
      expect([cause, box], everyElement(greaterThanOrEqualTo(0)));
      final afterCause = stops[cause + 1];
      final afterBox = stops[box + 1];

      await form.field('cause').focus();
      await screen.keys.typeAsTheBrowserAtOnce('⏎ЛН-778899');
      expect(screen.focusedFieldName, afterCause);
      expect(form.field(afterCause).text, 'ЛН-778899');

      await form.field('shortTenure').focus();
      final checked = form.field('shortTenure').value;
      await screen.keys.typeAsTheBrowserAtOnce(' ⏎45');
      expect(form.field('shortTenure').value, isNot(checked));
      expect(screen.focusedFieldName, afterBox);
      expect(form.field(afterBox).text, '45');
    });
  }

  // Does the same in the header of every document type: each field one can type
  // into that follows directly after a list or a check box gets what is typed
  // immediately after Enter there, with no character lost or doubled.
  for (final mode in ['desktop', 'web, semantics off', 'web, semantics on']) {
    testWidgets('$mode: every document type: what is typed at once after '
        'Enter in a list or a check box goes whole into the field after it', (
      tester,
    ) async {
      if (mode != 'desktop') {
        refKeepsTypedKeys = true;
        addTearDown(() => refKeepsTypedKeys = kIsWeb);
        final hasFocus = browserTextFieldHasFocus;
        final plain = mode == 'web, semantics off';
        browserTextFieldHasFocus = () => plain;
        addTearDown(() => browserTextFieldHasFocus = hasFocus);
      }
      // What a user types into a field of this kind, and what the field keeps
      // of it (a date and a number get their separators).
      String? sample(FieldKind kind) => switch (kind) {
        FieldKind.string => 'ЛН-77',
        FieldKind.int_ => '45',
        FieldKind.amount ||
        FieldKind.decimal ||
        FieldKind.qty ||
        FieldKind.price ||
        FieldKind.rate => '1500,5',
        FieldKind.date => '01022026',
        // For a reference, the search starts from what is typed.
        FieldKind.ref => 'Смак',
        FieldKind.account => '631',
        _ => null,
      };
      String essence(String text) =>
          text.replaceAll(RegExp(r'[^0-9A-Za-zА-ЩЬЮЯЄІЇҐа-щьюяєіїґ]'), '');
      final lost = <String>[];
      var checked = 0;
      for (final meta in types) {
        final fields = _header(meta);
        final byName = {for (final f in fields) f.name: f};
        FormBuilderHarness? form;
        List<String> stops = const [];
        for (var i = 0; i + 1 < fields.length; i++) {
          if (form == null) {
            form = await _pumpForm(tester, meta.code, fields);
            stops = form.fieldNames.where(byName.containsKey).toList();
          }
          if (i + 1 >= stops.length) break;
          final from = byName[stops[i]]!;
          final to = byName[stops[i + 1]]!;
          if (from.kind != FieldKind.bool_ && from.kind != FieldKind.enum_) {
            continue;
          }
          final typed = sample(to.kind);
          if (typed == null) continue;
          await form.field(from.name).focus();
          await ScreenHarness(tester).keys.typeAsTheBrowserAtOnce('⏎$typed');
          checked++;
          final text = form.field(to.name).text;
          if (essence(text) != essence(typed)) {
            lost.add('${meta.code}: ${to.name} «$text», не «$typed»');
          }
          // The next pair goes into a fresh form, so the typed values do not
          // carry over.
          form = null;
        }
      }
      expect(checked, greaterThan(10), reason: 'пар «список/прапорець → поле»');
      expect(lost, isEmpty, reason: 'набране одразу після Enter загубилось');
    });
  }

  testWidgets('every document type: Enter after Enter with no frame between '
      'goes from the first field of the header to the last one, one field '
      'an Enter', (tester) async {
    final lost = <String>[];
    for (final meta in types) {
      final fields = _header(meta);
      if (fields.length < 2) continue;
      final form = await _pumpForm(tester, meta.code, fields);
      final screen = ScreenHarness(tester);
      final stops = form.fieldNames
          .where(fields.map((f) => f.name).contains)
          .toList();
      await form.field(stops.first).focus();
      await screen.keys.entersAsTheBrowserAtOnce(stops.length - 1);
      final at = screen.focusedFieldName;
      if (at != stops.last) lost.add('${meta.code}: $at, не ${stops.last}');
    }
    expect(lost, isEmpty, reason: 'швидкі Enter загубились у цих шапках');
  });
}
