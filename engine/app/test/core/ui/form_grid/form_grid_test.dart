// `FormGrid`, `FormBody` and `FormLayoutPolicy` («Сітка форми»): groups by
// `facet`, spans by kind, columns by width, the narrow form, one scroll.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';
import 'package:oblik/core/ui/form_grid/form_grid.dart';

import '../../../harness_core/harness.dart';
import 'form_grid_harness.dart';

/// A counterparty-like type: fields without a group, three facets, an
/// optional field without a group after them and a service field.
const _fields = [
  FieldMeta(
    name: 'kind',
    label: 'Вид',
    kind: FieldKind.enum_,
    required: true,
    enumValues: [EnumValue(value: 'LEGAL', label: 'Юридична особа')],
  ),
  FieldMeta(name: 'fullName', label: 'Повне найменування', kind: .string),
  FieldMeta(
    name: 'edrpou',
    label: 'ЄДРПОУ',
    kind: FieldKind.string,
    semantic: FieldSemantic.edrpou,
    summary: true,
  ),
  FieldMeta(
    name: 'ipn',
    label: 'ІПН',
    kind: FieldKind.string,
    constraints: FieldConstraints(maxLength: 12),
    facet: 'Податки',
  ),
  FieldMeta(
    name: 'vatPayer',
    label: 'Платник ПДВ',
    kind: FieldKind.bool_,
    facet: 'Податки',
  ),
  FieldMeta(name: 'person', label: 'Фізична особа', kind: FieldKind.string),
  FieldMeta(
    name: 'address',
    label: 'Адреса',
    kind: FieldKind.text,
    facet: 'Контакти',
  ),
  FieldMeta(
    name: 'limit',
    label: 'Ліміт',
    kind: FieldKind.amount,
    facet: 'Контакти',
  ),
  FieldMeta(
    name: 'iban',
    label: 'IBAN',
    kind: FieldKind.string,
    semantic: FieldSemantic.iban,
    facet: 'Розрахунки',
  ),
  FieldMeta(name: 'secret', label: 'Службове', kind: .string, service: true),
];

List<FormGridGroup> _groups(
  List<FieldMeta> fields, {
  Map<String, Object?> values = const {},
  Set<String> invisible = const {},
}) => FormLayoutPolicy.groups(
  typeFields: fields,
  cell: (f) => f.hidden || invisible.contains(f.name)
      ? null
      : FormGridField(
          meta: f,
          child: FieldEditor(
            key: ValueKey('field:${f.name}'),
            meta: f,
            value: values[f.name],
            onChanged: (_, _, {required commit}) {},
          ),
        ),
);

/// Groups of bare fields (no editors): for the rules alone.
List<FormGridGroup> _plain(List<List<FieldMeta>> groups) => [
  for (final (i, g) in groups.indexed)
    FormGridGroup(
      title: groups.length == 1 ? null : 'Група $i',
      fields: [
        for (final f in g) FormGridField(meta: f, child: const SizedBox()),
      ],
    ),
];

FieldMeta _f(String name, FieldKind kind, {String label = 'Поле'}) =>
    FieldMeta(name: name, label: label, kind: kind);

/// «Title: field, field» of every group.
List<String> _summary(List<FormGridGroup> groups) => [
  for (final g in groups)
    '${g.title}: ${[for (final f in g.fields) f.name].join(', ')}',
];

/// The field names of [plan], in grid order.
List<String> _order(FormPlan plan) => [
  for (final column in plan.columns)
    for (final g in column)
      for (final row in g.rows)
        for (final c in row) c.field.name,
];

/// The tracks of every cell of [plan], row by row.
List<List<int>> _rowTracks(FormPlan plan) => [
  for (final column in plan.columns)
    for (final g in column)
      for (final row in g.rows) [for (final c in row) c.tracks],
];

/// The form widths that windows from 240 to 3840 px give.
final _widths = [for (var w = 240.0; w <= 3840; w += 23) w];

Future<FormGridHarness> _pump(
  WidgetTester tester,
  double width,
  List<FormGridGroup> groups,
) async {
  tester.view.physicalSize = Size(width, 900);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(
        body: SingleChildScrollView(child: FormGrid(groups: groups)),
      ),
    ),
  );
  return ScreenHarness(tester).first(FormGridHarness.kind);
}

/// Rows of [heights] as `FormGrid` stacks them: 12 above the first, 12
/// between, each a [FormUnit].
Widget _rows(List<double> heights) => Padding(
  padding: const EdgeInsets.only(top: 12),
  child: Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      for (final (i, h) in heights.indexed) ...[
        if (i > 0) const SizedBox(height: 12),
        FormUnit(child: SizedBox(height: h)),
      ],
    ],
  ),
);

Future<FormBodyHarness> _pumpBody(
  WidgetTester tester, {
  required double fieldsHeight,
  List<double>? rows,
  List<double>? rightRows,
  bool withRest = true,
  double? footerHeight,
  double? restInSight,
  Size window = const Size(800, 600),
  double? restExtent,
  double? afterHeight,
  double? afterExtent,
}) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(
        body: FormBody(
          fields: rows == null
              ? SizedBox(height: fieldsHeight)
              : Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Expanded(child: _rows(rows)),
                    if (rightRows != null) Expanded(child: _rows(rightRows)),
                  ],
                ),
          restMinHeight: 200,
          restInSight: restInSight,
          rest: withRest ? const ColoredBox(color: Color(0x00000000)) : null,
          footer: footerHeight == null
              ? null
              : SizedBox(
                  height: footerHeight,
                  child: const ColoredBox(color: Color(0x00000000)),
                ),
          restExtent: restExtent,
          after: afterHeight == null
              ? null
              : SizedBox(
                  height: afterHeight,
                  child: const ColoredBox(color: Color(0x00000000)),
                ),
          afterExtent: afterExtent,
        ),
      ),
    ),
  );
  return ScreenHarness(tester).first(FormBodyHarness.kind);
}

/// The least width of a form of [columns] columns of groups.
double _columnsFrom(int columns) =>
    columns * DsForm.columnMinWidth + (columns - 1) * DsForm.columnGap;

void main() {
  group('body', () {
    testWidgets('while the fields fit, the table parts take the rest of '
        'the pane', (tester) async {
      final body = await _pumpBody(tester, fieldsHeight: 250);
      expect(body.rest.size.height, 350);
      expect(body.scrollExtent, 0);
    });

    testWidgets('fields taller than the pane scroll; the table parts keep '
        'their least height and are reached by scrolling', (tester) async {
      final body = await _pumpBody(tester, fieldsHeight: 700);
      // Below the pane until the body is scrolled.
      expect(body.rest.isVisible, isFalse);
      expect(body.scrollExtent, 300);
      await body.scrollToEnd();
      expect(body.rest.size.height, 200);
      expect(body.rest.rect.bottom, 600);
    });

    testWidgets('the footer (the comment and the totals of a document) '
        'stays at the bottom of the pane while the fields scroll', (
      tester,
    ) async {
      final body = await _pumpBody(tester, fieldsHeight: 700, footerHeight: 50);
      expect(body.footer.isVisible, isTrue);
      expect(body.footer.rect.bottom, 600);
      // The scroll ends above the footer: 700 + 200 in 550.
      expect(body.scrollExtent, 350);
      await body.scrollToEnd();
      expect(body.footer.rect.bottom, 600);
      expect(body.rest.rect.bottom, 550);
    });

    // A receipt from a non-resident at 1280×700 with two notes and a tall
    // header must not leave every row of the table out of sight.
    testWidgets('with restInSight tall fields scroll on their own above the '
        'table parts kept in sight', (tester) async {
      final body = await _pumpBody(
        tester,
        fieldsHeight: 700,
        footerHeight: 50,
        restInSight: 150,
      );
      expect(body.rest.isVisible, isTrue);
      expect(body.rest.size.height, 150);
      expect(body.rest.rect.bottom, 550);
      // The fields scroll: 700 in 400.
      expect(body.scrollExtent, 300);
    });

    // «Роботи виконано з / по» of an act of a civil contract at
    // 1440×810 were cut in two by the tabs of the table parts.
    testWidgets('with restInSight a row the edge of the pane would cut is not '
        'shown until it is scrolled in whole', (tester) async {
      // Rows of 56 every 68 from 12: a room of 400 would cut the sixth
      // (352–408). Five rows are shown and the sixth is not, and the pane ends
      // under the fifth (340 + 12), with no empty band where the sixth was; the
      // table parts take the freed 48.
      final body = await _pumpBody(
        tester,
        fieldsHeight: 0,
        rows: [for (var i = 0; i < 10; i++) 56],
        footerHeight: 50,
        restInSight: 150,
      );
      expect(body.fieldsPane.size.height, 352);
      expect(body.units.length, 5);
      expect(body.cutUnits, isEmpty);
      expect(body.rest.size.height, 198);
      expect(body.rest.rect.top, 352);
      // Once scrolled, the rows at both edges stay whole or hidden, and the
      // pane keeps its height, so the table parts do not move while scrolling.
      await body.scrollBy(30);
      expect(body.cutUnits, isEmpty);
      expect(body.units.length, 4, reason: 'the first one is cut at the top');
      expect(body.fieldsPane.size.height, 352);
      await body.scrollToEnd();
      expect(body.cutUnits, isEmpty);
      expect(body.units.length, 5);
      expect(body.fieldsPane.size.height, 352);
    });

    // A payment on an act, dated before the act, at 1280×700: the error under
    // «Дата» makes the first row taller than the pane, and the pane must still
    // show the fields.
    testWidgets('with restInSight a row taller than the pane is shown, cut '
        'by its edges, at every scroll; the rows that fit stay whole', (
      tester,
    ) async {
      final body = await _pumpBody(
        tester,
        fieldsHeight: 0,
        rows: [56, 520, 56],
        footerHeight: 50,
        restInSight: 150,
      );
      expect(body.fieldsPane.size.height, 400);
      // The first row and the top of the tall one.
      expect(body.units.length, 2);
      expect(body.cutUnits.length, 1);
      expect(body.cutUnits.single.height, 520);
      await body.scrollBy(200);
      expect(body.units.length, 1, reason: 'the first one is cut at the top');
      expect(body.cutUnits.single.height, 520);
      await body.scrollToEnd();
      expect(
        body.units.length,
        2,
        reason: 'the bottom of the tall one, the last',
      );
      expect(body.cutUnits.single.height, 520);
    });

    testWidgets('two columns of rows of other heights: each shows the rows '
        'that fit whole', (tester) async {
      // Left: rows of 56 (…, 284–340, 352–408); right: rows of 80 (…, 288–368,
      // 380–460). The edge at 400 cuts 352–408 on the left and 380–460 on the
      // right: five rows on the left, four on the right; the pane ends under
      // the lowest of them (368 + 12).
      final body = await _pumpBody(
        tester,
        fieldsHeight: 0,
        rows: [for (var i = 0; i < 10; i++) 56],
        rightRows: [for (var i = 0; i < 6; i++) 80],
        footerHeight: 50,
        restInSight: 150,
      );
      expect(body.fieldsPane.size.height, 380);
      expect(body.cutUnits, isEmpty);
      expect(body.units.length, 9);
    });

    // Under two strips and beside a panel of a module at 1280×700, a pane held
    // to the edge of its room would show an empty band where «Склад», cut by
    // the edge, was.
    testWidgets('with restInSight a lower window: the pane still ends under '
        'its last whole row, the table parts take the rest', (tester) async {
      // Room 520 - 50 - 150 = 320 cuts the fifth row (284–340): the pane ends
      // under the fourth (272 + 12).
      final body = await _pumpBody(
        tester,
        fieldsHeight: 0,
        rows: [for (var i = 0; i < 10; i++) 56],
        footerHeight: 50,
        restInSight: 150,
        window: const Size(800, 520),
      );
      expect(body.fieldsPane.size.height, 284);
      expect(body.units.length, 4);
      expect(body.bandUnderUnits, 12);
      expect(body.rest.size.height, 470 - 284);
    });

    testWidgets('with restInSight fields that fit lay out as before', (
      tester,
    ) async {
      final body = await _pumpBody(tester, fieldsHeight: 250, restInSight: 150);
      expect(body.rest.size.height, 350);
      expect(body.scrollExtent, 0);
    });

    testWidgets('a form without table parts scrolls its fields', (
      tester,
    ) async {
      final body = await _pumpBody(tester, fieldsHeight: 700, withRest: false);
      expect(body.hasRest, isFalse);
      expect(body.scrollExtent, 100);
    });
  });

  // On a phone, upright or sideways, the body is a single scroll: the fields,
  // the rest as tall as it wants, the footer and what the host puts after it
  // (the postings of a document).
  group('phone', () {
    testWidgets('the fields, the rest, the footer and the part after it '
        'stand in one scroll, top to bottom', (tester) async {
      final body = await _pumpBody(
        tester,
        window: const Size(390, 844),
        fieldsHeight: 500,
        restExtent: 300,
        footerHeight: 60,
        afterHeight: 200,
      );
      expect(body.isOneScroll, isTrue);
      final rest = body.boxOf(FormBody.restKey);
      final footer = body.boxOf(FormBody.footerKey);
      final after = body.boxOf(FormBody.afterKey);
      expect(rest.height, 300);
      expect(rest.top, 500);
      expect(footer.top, rest.bottom);
      expect(after.top, footer.bottom);
      expect(after.height, 200);
      expect(body.scrollExtent, 500 + 300 + 60 + 200 - 844);
    });

    testWidgets('the rest keeps its least height and otherwise never takes '
        'the whole scroll: a strip of the form stays in sight', (tester) async {
      var body = await _pumpBody(
        tester,
        window: const Size(844, 390),
        fieldsHeight: 100,
        restExtent: 2000,
        footerHeight: 40,
      );
      expect(body.isOneScroll, isTrue);
      expect(body.boxOf(FormBody.restKey).height, 390 - FormBody.flowGrip);
      body = await _pumpBody(
        tester,
        window: const Size(390, 844),
        fieldsHeight: 100,
        restExtent: 40,
      );
      expect(body.boxOf(FormBody.restKey).height, 200);
      // In a window lower than the minimum height, the minimum height applies.
      body = await _pumpBody(
        tester,
        window: const Size(844, 200),
        fieldsHeight: 100,
        restExtent: 2000,
      );
      expect(body.boxOf(FormBody.restKey).height, 200);
    });

    testWidgets('the part after the footer takes its extent, within the '
        'scroll', (tester) async {
      final body = await _pumpBody(
        tester,
        window: const Size(844, 390),
        fieldsHeight: 100,
        afterHeight: 10,
        afterExtent: 1000,
      );
      expect(body.boxOf(FormBody.afterKey).height, 390 - FormBody.flowGrip);
    });

    testWidgets('a tablet keeps the footer under the scroll and shows no part '
        'after it', (tester) async {
      final body = await _pumpBody(
        tester,
        window: const Size(820, 1180),
        fieldsHeight: 250,
        footerHeight: 40,
        afterHeight: 100,
      );
      expect(body.isOneScroll, isFalse);
      expect(body.hasAfter, isFalse);
    });
  });

  group('groups', () {
    test('fields go to the group of their facet in the order of the model; '
        'the main group «Основне» is first', () {
      expect(_summary(_groups(_fields)), [
        'Основне: kind, fullName, edrpou, person',
        'Податки: ipn, vatPayer',
        'Контакти: address, limit',
        'Розрахунки: iban',
      ]);
    });

    test('there is no block «Додатково»: every field without a group is in '
        '«Основне», also after the key ones', () {
      final groups = _groups(_fields);
      expect(groups.map((g) => g.title), isNot(contains('Додатково')));
      expect(groups.first.fields.last.name, 'person');
    });

    test('the standard requisites open the main group', () {
      final groups = FormLayoutPolicy.groups(
        typeFields: _fields,
        leading: [
          FormGridField(
            meta: _f('number', FieldKind.string),
            child: const SizedBox(),
          ),
          FormGridField(
            meta: _f('date', FieldKind.date),
            child: const SizedBox(),
          ),
        ],
        cell: (f) =>
            f.hidden ? null : FormGridField(meta: f, child: const SizedBox()),
      );
      expect(
        _summary(groups).first,
        'Основне: number, date, kind, fullName, '
        'edrpou, person',
      );
    });

    test('a type without facets is one group without a title', () {
      final plain = [
        for (final f in _fields)
          if (f.facet == null) f,
      ];
      final groups = _groups(plain);
      expect(groups, hasLength(1));
      expect(groups.single.title, isNull);
      expect(
        [for (final f in groups.single.fields) f.name],
        ['kind', 'fullName', 'edrpou', 'person'],
      );
    });

    test('the group of a field does not depend on what is visible now', () {
      final groups = _groups(_fields, invisible: {'edrpou', 'ipn'});
      expect(_summary(groups), [
        'Основне: kind, fullName, person',
        'Податки: vatPayer',
        'Контакти: address, limit',
        'Розрахунки: iban',
      ]);
    });
  });

  group('spans', () {
    FormSpan of(FieldMeta f) => FormLayoutPolicy.spanOf(f);

    test('S — a date, a month and a number of any kind', () {
      for (final kind in [
        FieldKind.date,
        FieldKind.period,
        FieldKind.amount,
        FieldKind.qty,
        FieldKind.decimal,
        FieldKind.int_,
      ]) {
        expect(of(_f('x', kind)), FormSpan.s, reason: '$kind');
      }
    });

    test('S — a string of a short semantic, the time among them, or of at '
        'most 12 characters', () {
      for (final semantic in [
        FieldSemantic.edrpou,
        FieldSemantic.rnokpp,
        FieldSemantic.edrpouOrRnokpp,
        FieldSemantic.ipn,
        FieldSemantic.code,
        FieldSemantic.year,
        FieldSemantic.percent,
        FieldSemantic.currencyCode,
        FieldSemantic.time,
      ]) {
        expect(
          of(
            FieldMeta(name: 'x', label: 'X', kind: .string, semantic: semantic),
          ),
          FormSpan.s,
          reason: '$semantic',
        );
      }
      expect(of(_fields[3]), FormSpan.s, reason: 'maxLength 12');
      expect(
        of(
          const FieldMeta(
            name: 'x',
            label: 'X',
            kind: FieldKind.string,
            constraints: FieldConstraints(maxLength: 13),
          ),
        ),
        FormSpan.m,
      );
    });

    test('S — «Внутрішній №» of a document (the role number): one track, not stretched by the free tracks of its row', () {
      const number = FieldMeta(
        name: 'number',
        label: 'Внутрішній №',
        kind: FieldKind.string,
        role: FieldRole.number,
      );
      expect(of(number), FormSpan.s);
      expect(FormLayoutPolicy.isElastic(number), isFalse);
      // The same string without the role is a string of any length: M.
      expect(
        of(const FieldMeta(name: 'n', label: 'Н', kind: FieldKind.string)),
        FormSpan.m,
      );
    });

    test('M — a reference, an account, a choice, a checkbox, a string', () {
      for (final kind in [
        FieldKind.ref,
        FieldKind.account,
        FieldKind.enum_,
        FieldKind.bool_,
        FieldKind.string,
      ]) {
        expect(of(_f('x', kind)), FormSpan.m, reason: '$kind');
      }
      expect(of(_fields[8]), FormSpan.m, reason: 'IBAN is not short');
    });

    test('a multi-line text takes the whole row of its column', () {
      expect(of(_f('x', FieldKind.text)), FormSpan.row);
      for (final width in [
        DsForm.columnMinWidth,
        _columnsFrom(2) - 1,
        2600.0,
      ]) {
        final p = FormLayoutPolicy.plan(
          _plain([
            [_f('a', FieldKind.date), _f('t', FieldKind.text)],
          ]),
          width,
        );
        expect(_rowTracks(p).last, [p.tracks], reason: 'width $width');
      }
    });

    test('numbers and dates keep their track; the other fields share the '
        'free tracks of a row, each at most doubles', () {
      // One column of 6 tracks.
      final p = FormLayoutPolicy.plan(
        _plain([
          [
            _f('d', FieldKind.date),
            _f('n', FieldKind.amount),
            _f('r', FieldKind.ref),
          ],
          [_f('s', FieldKind.string)],
        ]),
        _columnsFrom(2) - 1,
      );
      expect(p.tracks, 6);
      // The reference takes the free tracks, 2 → 4, while the date and the
      // amount stay at one.
      expect(_rowTracks(p), [
        [1, 1, 4],
        // A string alone in its row: 2 → 4, not 6.
        [4],
      ]);
    });

    test('a label that does not fit widens a field, by the estimate when '
        'nothing measures it', () {
      int tracks(FieldMeta f, {LabelWidth? label}) {
        final groups = _plain([
          [f],
        ]);
        final p = label == null
            ? FormLayoutPolicy.plan(groups, DsForm.columnMinWidth)
            : FormLayoutPolicy.plan(
                groups,
                DsForm.columnMinWidth,
                label: label,
              );
        return _rowTracks(p).single.single;
      }

      const short = FieldMeta(name: 'n', label: 'Пробіг, км', kind: .decimal);
      const long = FieldMeta(
        name: 'n',
        label: 'Робота автономного обігрівача за зміну, год',
        kind: FieldKind.decimal,
      );
      expect(tracks(short), DsForm.spanS);
      expect(tracks(long), DsForm.spanM);
      // The measure is a parameter of the rule.
      expect(
        tracks(short, label: (_, {required checkbox}) => 2 * DsForm.track),
        DsForm.spanM + 1,
      );
    });

    // «Базовий місяць індексації» of the card of an employee and «Дата звіту
    // (акта) контрагента» were cut by the button of the calendar.
    test('the button inside a field takes its room from the label', () {
      int tracks(FieldKind kind, double label) => _rowTracks(
        FormLayoutPolicy.plan(
          _plain([
            [_f('x', kind)],
          ]),
          DsForm.columnMinWidth,
          label: (_, {required checkbox}) => label,
        ),
      ).single.single;

      const fits = DsForm.track - DsForm.labelChrome;
      expect(tracks(FieldKind.decimal, fits), DsForm.spanS);
      expect(tracks(FieldKind.date, fits), DsForm.spanM);
      expect(tracks(FieldKind.period, fits), DsForm.spanM);
      expect(tracks(FieldKind.date, fits - DsForm.labelButton), DsForm.spanS);
    });
  });

  group('columns', () {
    final groups = _groups(_fields);

    test('a track is never narrower than DsForm.track; the gap between '
        'tracks is DsForm.gap', () {
      for (final width in _widths) {
        final p = FormLayoutPolicy.plan(groups, width);
        expect(
          p.trackWidth,
          greaterThanOrEqualTo(width < DsForm.track ? width : DsForm.track),
          reason: 'width $width',
        );
        expect(p.widthOf(2), 2 * p.trackWidth + DsForm.gap);
      }
    });

    test('a column of groups has at least DsForm.columnTracks tracks, '
        'unless the form is narrow', () {
      for (final width in _widths) {
        final p = FormLayoutPolicy.plan(groups, width);
        if (width >= DsForm.columnMinWidth) {
          expect(p.narrow, isFalse, reason: 'width $width');
          expect(p.tracks, greaterThanOrEqualTo(DsForm.columnTracks));
        } else {
          expect(p.narrow, isTrue, reason: 'width $width');
        }
      }
    });

    test('a column more as soon as one more of the least width fits, up to '
        'four', () {
      int at(double width) =>
          FormLayoutPolicy.plan(groups, width).columns.length;
      expect(at(DsForm.columnMinWidth), 1);
      for (var n = 2; n <= DsForm.maxColumns; n++) {
        expect(at(_columnsFrom(n) - 1), n - 1);
        expect(at(_columnsFrom(n)), n);
      }
      expect(at(3840), DsForm.maxColumns);
      // wider: the four columns get more tracks, not wider fields
      expect(FormLayoutPolicy.plan(groups, 3600).tracks, 5);
    });

    test('not more columns than groups', () {
      final two = groups.take(2).toList();
      expect(FormLayoutPolicy.plan(two, 3000).columns, hasLength(2));
    });

    test('a group is never split between columns', () {
      for (final width in _widths) {
        final p = FormLayoutPolicy.plan(groups, width);
        final titles = [
          for (final column in p.columns)
            for (final g in column) g.title,
        ];
        expect(titles, [for (final g in groups) g.title], reason: '$width');
      }
    });

    test('narrow: below the least column one column of two tracks — short fields two '
        'in a row, the rest the whole row', () {
      final p = FormLayoutPolicy.plan(
        _plain([
          [
            _f('d1', FieldKind.date),
            _f('d2', FieldKind.date),
            _f('r', FieldKind.ref),
            _f('n', FieldKind.amount),
            _f('t', FieldKind.text),
          ],
        ]),
        DsForm.columnMinWidth - 1,
      );
      expect(p.columns, hasLength(1));
      expect(p.tracks, 2);
      expect(_rowTracks(p), [
        [1, 1],
        [2],
        [1],
        [2],
      ]);
    });

    test('narrow: below 332 px one track, a field a row', () {
      final p = FormLayoutPolicy.plan(
        groups,
        2 * DsForm.track + DsForm.gap - 1,
      );
      expect(p.tracks, 1);
      expect(
        _rowTracks(p).every((r) => r.length == 1 && r.single == 1),
        isTrue,
      );
      expect(FormLayoutPolicy.plan(groups, 332).tracks, 2);
    });

    test('no row is wider than its column at any width from 240 to 3840', () {
      for (final width in _widths) {
        final p = FormLayoutPolicy.plan(groups, width);
        final total =
            p.columns.length * p.columnWidth +
            (p.columns.length - 1) * DsForm.columnGap;
        expect(total, lessThanOrEqualTo(width), reason: 'width $width');
        for (final row in _rowTracks(p)) {
          final tracks = row.fold<int>(0, (s, t) => s + t);
          expect(tracks, lessThanOrEqualTo(p.tracks), reason: '$width');
          expect(p.widthOf(tracks), lessThanOrEqualTo(p.columnWidth));
        }
      }
    });

    test('a type without groups is one group on the whole width', () {
      final p = FormLayoutPolicy.plan(
        _plain([
          [for (var i = 0; i < 4; i++) _f('f$i', FieldKind.ref)],
        ]),
        2400,
      );
      expect(p.columns, hasLength(1));
      expect(p.columns.single.single.title, isNull);
      expect(p.tracks, FormLayoutPolicy.tracksIn(2400));
    });

    test('a type without groups flows into columns only when a column gets '
        'at least 5 rows', () {
      List<List<FormGridGroup>> of(int n) => [
        _plain([
          [for (var i = 0; i < n; i++) _f('f$i', FieldKind.text)],
        ]),
      ];
      // Two columns are possible; 9 rows give one 5 and one 4.
      final width = _columnsFrom(2);
      expect(FormLayoutPolicy.plan(of(9).single, width).columns, hasLength(1));
      final p = FormLayoutPolicy.plan(of(10).single, width);
      expect(p.columns, hasLength(2));
      expect(_order(p), [for (var i = 0; i < 10; i++) 'f$i']);
    });

    test('the order of the fields is the order of the model, group by '
        'group, at every width', () {
      final expected = [
        for (final g in groups)
          for (final f in g.fields) f.name,
      ];
      for (final width in _widths) {
        expect(
          _order(FormLayoutPolicy.plan(groups, width)),
          expected,
          reason: 'width $width',
        );
      }
    });
  });

  group('widget', () {
    testWidgets('a wide form puts the groups side by side, a laptop — in two '
        'columns, a narrow window — in one', (tester) async {
      var grid = await _pump(tester, 2200, _groups(_fields));
      expect(grid.columns, 4);
      expect(grid.groupTitles, [
        ['Основне'],
        ['Податки'],
        ['Контакти'],
        ['Розрахунки'],
      ]);
      expect(grid.title('Податки').text, 'Податки');

      grid = await _pump(tester, 1100, _groups(_fields));
      expect(grid.columns, 2);

      grid = await _pump(tester, 420, _groups(_fields));
      expect(grid.columns, 1);
      expect(grid.isNarrow, isTrue);
      expect(grid.tracks, 2);
      // A text and a reference take the row, short fields share it.
      expect(grid.tracksOf('address'), 2);
      expect(grid.tracksOf('limit'), 1);
      expect(tester.takeException(), isNull);
    });

    testWidgets('nothing overflows from 240 to 3840 px, at every width that '
        'adds a column too', (tester) async {
      for (final width in [
        240.0,
        332.0,
        for (var n = 1; n <= DsForm.maxColumns; n++) _columnsFrom(n),
        3840.0,
      ]) {
        await _pump(tester, width, _groups(_fields, values: {'person': 'x'}));
        expect(tester.takeException(), isNull, reason: 'width $width');
      }
    });

    testWidgets('the grid measures a label with the style it is drawn in', (
      tester,
    ) async {
      // 20 letters: the estimate fits them into one track, but the test font
      // (every letter a square of the font size) does not.
      const field = FieldMeta(
        name: 'n',
        label: 'Пробіг за зміну, км.',
        kind: FieldKind.decimal,
      );
      expect(
        _rowTracks(
          FormLayoutPolicy.plan(
            _plain([
              [field],
            ]),
            DsForm.columnMinWidth,
          ),
        ),
        [
          [1],
        ],
      );
      final grid = await _pump(tester, DsForm.columnMinWidth, [
        FormGridGroup(
          fields: [
            FormGridField(
              meta: field,
              child: FieldEditor(
                meta: field,
                value: null,
                onChanged: (_, _, {required commit}) {},
              ),
            ),
          ],
        ),
      ]);
      expect(grid.tracksOf('n'), 2);
    });

    testWidgets('a field keeps what is typed and its focus when the grid '
        'moves it to another column', (tester) async {
      var grid = await _pump(tester, 2200, _groups(_fields));
      final iban = grid.byKey(
        TextFieldHarness.kind,
        const ValueKey('field:iban'),
      );
      await iban.enterText('UA00');
      expect(grid.screen.focusedFieldName, 'iban');
      grid = await _pump(tester, 600, _groups(_fields));
      expect(grid.columns, 1);
      expect(
        grid.byKey(TextFieldHarness.kind, const ValueKey('field:iban')).text,
        'UA00',
      );
      expect(grid.screen.focusedFieldName, 'iban');
    });

    for (final (width, columns) in [(600.0, 1), (1100.0, 2), (2200.0, 4)]) {
      testWidgets('Tab goes through the fields in the order of the grid on '
          '$columns column(s): a group row by row, a column down, then the '
          'next column', (tester) async {
        final grid = await _pump(tester, width, _groups(_fields));
        expect(grid.columns, columns);
        final order = grid.fieldOrder;
        await grid.first(TextFieldHarness.kind).focus();
        final visited = <String?>[grid.screen.focusedFieldName];
        // «Вид» (the first field) is a choice; Tab starts from the first
        // text field after it
        final rest = order.sublist(order.indexOf(visited.first!));
        for (var i = 0; i < 2 * rest.length; i++) {
          if (visited.length == rest.length) break;
          await grid.keys.tab();
          final name = grid.screen.focusedFieldName;
          if (name != null && name != visited.last) visited.add(name);
        }
        expect(visited, rest, reason: 'width $width');
      });
    }

    testWidgets('the hint stays in the field: nothing stands under it', (
      tester,
    ) async {
      const hinted = [
        FieldMeta(
          name: 'zip',
          label: 'Поштовий індекс',
          kind: FieldKind.string,
          hint: '5 цифр',
        ),
      ];
      final grid = await _pump(tester, 800, _groups(hinted));
      final field = grid.first(TextFieldHarness.kind);
      expect(field.hintText, '5 цифр');
      expect(field.helperText, isNull);
    });
  });
}
