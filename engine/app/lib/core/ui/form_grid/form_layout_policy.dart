import 'dart:math' as math;

import 'package:material_ui/material_ui.dart' show Widget;

import '../../models/meta.dart';
import '../ds/ds.dart';

/// Width step of a field on the form grid ([DsForm]).
enum FormSpan {
  /// A date, a month, a number, a short code, a time: one track.
  s(DsForm.spanS),

  /// A reference, an account, a choice, a checkbox, a string: two tracks.
  m(DsForm.spanM),

  /// A multi-line text: the whole row of its column.
  row(null);

  const FormSpan(this.tracks);

  /// The span in tracks; `null` means as many as the column has.
  final int? tracks;
}

/// Width of a [label] as the form draws it: the floating label of a field,
/// or the text beside a checkbox ([checkbox]).
typedef LabelWidth = double Function(String label, {required bool checkbox});

/// One field of a form: what the policy needs to know of it ([meta]) and
/// the editor to show ([child]).
class FormGridField {
  const FormGridField({required this.meta, required this.child, this.span});

  /// The field: its kind, label, semantic, constraints and group.
  final FieldMeta meta;

  /// The editor (`FieldEditor`, a read-only display).
  final Widget child;

  /// The span of an editor that holds more than its [meta] says, such as the
  /// period «01.03.2026 — 31.03.2026» of two dates (`DsPeriodRangeField`,
  /// [FormSpan.m]); `null` means the span follows the kind of [meta]
  /// ([FormLayoutPolicy .spanOf]).
  final FormSpan? span;

  String get name => meta.name;
}

/// A group of form fields in traversal order.
class FormGridGroup {
  const FormGridGroup({required this.fields, this.title});

  /// The model's semantic group (`FieldMeta.facet`), «Основне» for the fields
  /// of the object itself; `null` for the only group of a type the model has
  /// not grouped.
  final String? title;
  final List<FormGridField> fields;
}

/// A field placed on a row: [tracks] tracks wide.
class FormCell {
  FormCell(this.field, this.base) : tracks = base;

  final FormGridField field;

  /// Tracks by the rules of the span, before a row was justified.
  final int base;
  int tracks;
}

/// A group laid out: its rows of cells.
class FormGroupPlan {
  FormGroupPlan({required this.title, required this.rows});

  final String? title;
  final List<List<FormCell>> rows;

  /// Estimated height: enough to balance the columns, not a measurement.
  double get height {
    var h = title == null ? 0.0 : DsForm.groupTitle;
    for (final (i, row) in rows.indexed) {
      if (i > 0) h += FormLayoutPolicy.rowGap(rows[i - 1], row);
      h += FormLayoutPolicy.rowHeight(row);
    }
    return h;
  }
}

/// A form laid out for a width: columns of groups on equal tracks.
class FormPlan {
  FormPlan({
    required this.tracks,
    required this.trackWidth,
    required this.columnWidth,
    required this.columns,
  });

  /// Tracks of a column.
  final int tracks;
  final double trackWidth;
  final double columnWidth;

  /// Columns left to right; a column is its groups top to bottom. The
  /// order of traversal: the first column down, then the second.
  final List<List<FormGroupPlan>> columns;

  /// Fewer tracks than a column of a wide form has: a single column, where a
  /// span wider than it takes the whole row.
  bool get narrow => tracks < DsForm.columnTracks;

  /// Width of a cell of [tracks] tracks.
  double widthOf(int tracks) => tracks * trackWidth + (tracks - 1) * DsForm.gap;
}

/// The shared layout rule of the generic forms (document header, catalog card):
/// which group a field belongs to, how wide it is and how many columns the form
/// has («Сітка форми»). The model says what a field is, and this policy decides
/// where it goes.
abstract final class FormLayoutPolicy {
  /// Title of the fields without a group when the form has other groups.
  static const mainTitle = 'Основне';

  /// A single group flows into several columns only if every column gets at
  /// least this many rows: a shorter group is read across, line by line, and
  /// takes fewer lines, so the parameters of a report leave the room to its
  /// table.
  static const _minRowsOfSplit = 5;

  // ---- groups -----------------------------------------------------------

  /// The groups of a form according to the model.
  ///
  /// [typeFields] holds every field of the type in metadata order (which group
  /// a field belongs to does not depend on what is visible now), [cell] gives a
  /// field's editor, or `null` for a field the form does not show, and
  /// [leading] holds the standard details that open the main group («Номер»,
  /// «Дата»; «Код», «Назва», «Група»).
  ///
  /// * A field with a `facet` goes to the group of that name; the groups follow
  ///   the order of their first field.
  /// * A field without one belongs to the object itself: the main group
  ///   «Основне», which comes first.
  /// * A type without facets is one group without a title.
  static List<FormGridGroup> groups({
    required List<FieldMeta> typeFields,
    required FormGridField? Function(FieldMeta field) cell,
    List<FormGridField> leading = const [],
  }) {
    final main = [...leading];
    final byFacet = <String, List<FormGridField>>{};
    for (final f in typeFields) {
      // The groups follow the order of the model, regardless of what is visible
      // now.
      final facet = f.facet;
      if (facet != null && !f.hidden) byFacet.putIfAbsent(facet, () => []);
      final c = cell(f);
      if (c == null) continue;
      if (facet != null) {
        byFacet[facet]!.add(c);
      } else {
        main.add(c);
      }
    }
    final titled = byFacet.values.any((g) => g.isNotEmpty);
    return [
      if (main.isNotEmpty)
        FormGridGroup(title: titled ? mainTitle : null, fields: main),
      for (final MapEntry(:key, :value) in byFacet.entries)
        if (value.isNotEmpty) FormGridGroup(title: key, fields: value),
    ];
  }

  // ---- spans ------------------------------------------------------------

  /// Semantics of a short string: a code or a number of a few characters.
  static const _shortSemantics = {
    FieldSemantic.edrpou,
    FieldSemantic.rnokpp,
    FieldSemantic.edrpouOrRnokpp,
    FieldSemantic.ipn,
    FieldSemantic.code,
    FieldSemantic.year,
    FieldSemantic.percent,
    FieldSemantic.currencyCode,
    FieldSemantic.time,
  };

  /// A string of at most this many characters counts as a code and gets the
  /// span S.
  static const _shortLength = 12;

  /// The span of a field according to what it holds. The number of a document
  /// («Внутрішній №», the role `number`) is S whatever its kind: «ПКО-000017»
  /// is a short code, and about 16 characters fit in one track.
  static FormSpan spanOf(FieldMeta f) => f.role == FieldRole.number
      ? FormSpan.s
      : switch (f.kind) {
          // A long text and a value of several parts (an address) read in one
          // line across the form.
          FieldKind.text ||
          FieldKind.composite ||
          FieldKind.analytics ||
          FieldKind.costAddress => FormSpan.row,
          // «розподілено: 3 частини» of a split row
          FieldKind.ref ||
          FieldKind.account ||
          FieldKind.enum_ ||
          FieldKind.bool_ ||
          FieldKind.analyticsSplit => FormSpan.m,
          FieldKind.string =>
            _shortSemantics.contains(f.semantic) ||
                    (f.constraints.maxLength ?? _shortLength + 1) <=
                        _shortLength
                ? FormSpan.s
                : FormSpan.m,
          // A date, a month, a number of any kind.
          FieldKind.date ||
          FieldKind.period ||
          FieldKind.int_ ||
          FieldKind.decimal ||
          FieldKind.amount ||
          FieldKind.qty ||
          FieldKind.price ||
          FieldKind.rate => FormSpan.s,
        };

  /// Whether a field takes the free tracks of its row: a text value of any
  /// length reads better in a wider box, while a number, a date or a code does
  /// not.
  static bool isElastic(FieldMeta f) => switch (f.kind) {
    FieldKind.ref ||
    FieldKind.account ||
    FieldKind.enum_ ||
    FieldKind.text ||
    FieldKind.composite ||
    FieldKind.analytics ||
    FieldKind.costAddress ||
    FieldKind.analyticsSplit => true,
    FieldKind.string => spanOf(f) != FormSpan.s,
    FieldKind.int_ ||
    FieldKind.decimal ||
    FieldKind.amount ||
    FieldKind.qty ||
    FieldKind.price ||
    FieldKind.rate ||
    FieldKind.date ||
    FieldKind.bool_ ||
    FieldKind.period => false,
  };

  /// The default [LabelWidth]: an estimate from the characters, so that the
  /// rules do not depend on a font (`FormGrid` measures the real text). A
  /// capital letter («РНОКПП», «ЄДРПОУ») is about a third wider than a
  /// lowercase one.
  static double estimateLabel(String label, {required bool checkbox}) {
    var n = 0.0;
    for (final ch in label.runes) {
      final s = String.fromCharCode(ch);
      n += s != s.toLowerCase() ? DsForm.capitalChars : 1;
    }
    return n * (checkbox ? DsForm.checkboxChar : DsForm.labelChar);
  }

  /// The buttons a field shows inside itself beside the label: a calendar, the
  /// arrow of a list; «Відкрити», «Очистити» and «Вибрати» of a reference.
  static int _buttonsOf(FieldMeta f) => switch (f.kind) {
    FieldKind.date || FieldKind.period || FieldKind.enum_ => 1,
    FieldKind.ref || FieldKind.account => 3,
    FieldKind.string => f.codeOf == null ? 0 : 3,
    FieldKind.text ||
    FieldKind.int_ ||
    FieldKind.decimal ||
    FieldKind.amount ||
    FieldKind.qty ||
    FieldKind.price ||
    FieldKind.rate ||
    FieldKind.bool_ ||
    FieldKind.composite ||
    FieldKind.analytics ||
    FieldKind.costAddress ||
    FieldKind.analyticsSplit => 0,
  };

  /// The part of the field [f] a label cannot use: the paddings and the
  /// buttons ([_buttonsOf]).
  static double _labelChrome(FieldMeta f) {
    final buttons = _buttonsOf(f);
    if (buttons == 0) return DsForm.labelChrome;
    return DsForm.labelChrome +
        DsForm.labelButton +
        (buttons - 1) * DsForm.labelNextButton;
  }

  /// Width the label of [f] needs in its field: the text as drawn («Назва
  /// *» of a required one) and the part of the field a label cannot use.
  static double _labelNeeds(FieldMeta f, LabelWidth label) =>
      f.kind == FieldKind.bool_
      ? label(f.label, checkbox: true) + DsForm.checkboxChrome
      : label(f.required ? '${f.label} *' : f.label, checkbox: false) +
            _labelChrome(f);

  /// The cell of [field] in a column of [tracks] tracks: the span by kind,
  /// widened until the label is readable; never wider than the column.
  static FormCell _cellOf(
    FormGridField field,
    int tracks,
    double Function(int tracks) widthOf,
    LabelWidth label,
  ) {
    final span = field.span ?? spanOf(field.meta);
    var n = math.min(span.tracks ?? tracks, tracks);
    final needs = _labelNeeds(field.meta, label);
    while (n < tracks && needs > widthOf(n)) {
      n++;
    }
    return FormCell(field, n);
  }

  // ---- rows -------------------------------------------------------------

  /// Splits a group into rows: the fields in order, with a new row when the
  /// next field does not fit. Then the free tracks of a row go to its elastic
  /// fields (each at most doubles), so that the rows end on the same edge where
  /// their fields allow it.
  static List<List<FormCell>> rows(
    List<FormGridField> fields,
    int tracks,
    double Function(int tracks) widthOf, {
    LabelWidth label = estimateLabel,
  }) {
    final rows = <List<FormCell>>[];
    var used = tracks;
    for (final f in fields) {
      final cell = _cellOf(f, tracks, widthOf, label);
      if (used + cell.tracks > tracks) {
        rows.add([]);
        used = 0;
      }
      rows.last.add(cell);
      used += cell.tracks;
    }
    for (final row in rows) {
      var free = tracks - row.fold<int>(0, (s, c) => s + c.tracks);
      final elastic = [
        for (final c in row)
          if (isElastic(c.field.meta)) c,
      ];
      var grew = true;
      while (free > 0 && grew) {
        grew = false;
        for (final c in elastic) {
          if (free > 0 && c.tracks < 2 * c.base) {
            c.tracks++;
            free--;
            grew = true;
          }
        }
      }
    }
    return rows;
  }

  /// The gap between two rows of a group: checkboxes one under another
  /// make a list, without the gap of two fields.
  static double rowGap(List<FormCell> above, List<FormCell> below) =>
      _checkboxes(above) && _checkboxes(below) ? 0 : DsForm.gap;

  static bool _checkboxes(List<FormCell> row) =>
      row.every((c) => c.field.meta.kind == FieldKind.bool_);

  /// Estimated height of a row: a multi-line text shows two lines.
  static double rowHeight(List<FormCell> row) =>
      row.any((c) => c.field.meta.kind == FieldKind.text)
      ? DsSize.fieldLabel + DsSize.control + DsLineHeight.body
      : DsSize.fieldLabel + DsSize.control;

  // ---- columns ----------------------------------------------------------

  /// Tracks that fit into [width].
  static int tracksIn(double width) =>
      math.max(1, ((width + DsForm.gap) / (DsForm.track + DsForm.gap)).floor());

  /// Columns of groups that fit into [width].
  static int columnsIn(double width) =>
      ((width + DsForm.columnGap) / (DsForm.columnMinWidth + DsForm.columnGap))
          .floor()
          .clamp(1, DsForm.maxColumns);

  /// Lays out [groups] for the available [width].
  ///
  /// * Columns: as many as fit ([columnsIn]), but no more than there are
  ///   groups. The groups fill the columns in order so that the tallest column
  ///   is as short as possible; traversal goes down the first column, then the
  ///   second.
  /// * A form of one group (a type the model has not grouped yet) uses the
  ///   whole width as one column of many tracks; with enough rows it flows into
  ///   columns like text.
  /// * Narrower than one column of [DsForm.columnTracks] tracks
  ///   ([DsForm.columnMinWidth]) it is the narrow form: one column of 2 tracks
  ///   or of 1, where a wider span takes the whole row.
  ///
  /// [label] gives the width of a label ([estimateLabel] by default).
  static FormPlan plan(
    List<FormGridGroup> groups,
    double width, {
    LabelWidth label = estimateLabel,
  }) {
    FormPlan build(int columns, {required bool split}) {
      final columnWidth = ((width - (columns - 1) * DsForm.columnGap) / columns)
          .floorToDouble();
      final tracks = tracksIn(columnWidth);
      final trackWidth = ((columnWidth - (tracks - 1) * DsForm.gap) / tracks)
          .floorToDouble();
      double widthOf(int n) => n * trackWidth + (n - 1) * DsForm.gap;
      var planned = [
        for (final g in groups)
          FormGroupPlan(
            title: g.title,
            rows: rows(g.fields, tracks, widthOf, label: label),
          ),
      ];
      if (split && planned.length == 1) {
        // One group flowing into columns: its rows are the units.
        final only = planned.single;
        planned = [
          for (final (i, row) in only.rows.indexed)
            FormGroupPlan(title: i == 0 ? only.title : null, rows: [row]),
        ];
      }
      return FormPlan(
        tracks: tracks,
        trackWidth: trackWidth,
        columnWidth: columnWidth,
        columns: _balance(planned, columns, split: split),
      );
    }

    if (groups.isEmpty) {
      return FormPlan(
        tracks: 1,
        trackWidth: width,
        columnWidth: width,
        columns: const [],
      );
    }
    final fit = tracksIn(width) < DsForm.columnTracks ? 1 : columnsIn(width);
    if (groups.length > 1) {
      return build(math.min(fit, groups.length), split: false);
    }
    for (var n = fit; n > 1; n--) {
      final p = build(n, split: true);
      final rows = p.columns.fold<int>(
        0,
        (s, c) => s + c.fold<int>(0, (s, g) => s + g.rows.length),
      );
      if (rows >= n * _minRowsOfSplit) return p;
    }
    return build(1, split: false);
  }

  /// [groups] in their order in [columns] columns, the tallest column as
  /// short as possible (the linear partition problem; the sizes are tiny).
  static List<List<FormGroupPlan>> _balance(
    List<FormGroupPlan> groups,
    int columns, {
    required bool split,
  }) {
    final n = groups.length;
    final k = math.min(columns, n);
    if (k <= 1) return [groups];
    final gap = split ? DsForm.gap : DsForm.groupGap;
    // Height of the groups i..j-1 in one column.
    double span(int i, int j) {
      var h = 0.0;
      for (var g = i; g < j; g++) {
        h += groups[g].height + (g > i ? gap : 0);
      }
      return h;
    }

    // best[c][j]: the least tallest column for the first j groups in c
    // columns; cut[c][j]: where the last of them starts
    final best = List.generate(
      k + 1,
      (_) => List.filled(n + 1, double.infinity),
    );
    final cut = List.generate(k + 1, (_) => List.filled(n + 1, 0));
    best[0][0] = 0;
    for (var c = 1; c <= k; c++) {
      for (var j = c; j <= n; j++) {
        for (var i = c - 1; i < j; i++) {
          final h = math.max(best[c - 1][i], span(i, j));
          // `<=`: of equal splits, take the later cut, which makes the first
          // columns taller
          if (h <= best[c][j]) {
            best[c][j] = h;
            cut[c][j] = i;
          }
        }
      }
    }
    final out = <List<FormGroupPlan>>[];
    var end = n;
    for (var c = k; c >= 1; c--) {
      final start = cut[c][end];
      out.insert(0, groups.sublist(start, end));
      end = start;
    }
    if (!split) return out;
    // The rows of one group: each column becomes one group again.
    return [
      for (final column in out)
        [
          FormGroupPlan(
            title: column.first.title,
            rows: [for (final g in column) ...g.rows],
          ),
        ],
    ];
  }
}
