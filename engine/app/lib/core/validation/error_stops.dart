/// The places of a form a failed save leads to, one by one: the first error
/// after «Записати» / «Провести», then «Наступна помилка» (F8) and
/// «Попередня помилка» (Shift+F8).
library;

import 'validation_errors.dart';

/// One error location in a form.
sealed class ErrorStop {
  const ErrorStop();
}

/// A field of the header or of the card ([ValidationError.headerField]).
final class FieldStop extends ErrorStop {
  const FieldStop(this.field);

  final String field;

  @override
  bool operator ==(Object other) => other is FieldStop && other.field == field;

  @override
  int get hashCode => field.hashCode;

  @override
  String toString() => 'FieldStop($field)';
}

/// A location in a table part: the cell of [row] in [column]; the first column
/// of [row] for an error of the whole row; the table itself (no [row]) for an
/// error of the whole table. So «Додайте хоча б один товар» puts the keyboard
/// into the empty grid, where Ins adds a row.
final class CellStop extends ErrorStop {
  const CellStop(this.table, {this.row, this.column});

  final String table;
  final int? row;
  final String? column;

  @override
  bool operator ==(Object other) =>
      other is CellStop &&
      other.table == table &&
      other.row == row &&
      other.column == column;

  @override
  int get hashCode => Object.hash(table, row, column);

  @override
  String toString() => 'CellStop($table, $row, $column)';
}

/// The error banner: holds the messages the form has no place for (the whole
/// document, a field it does not show) or an error without any field message at
/// all. Its text is read out when it takes the focus.
final class BannerStop extends ErrorStop {
  const BannerStop();

  @override
  bool operator ==(Object other) => other is BannerStop;

  @override
  int get hashCode => (BannerStop).hashCode;

  @override
  String toString() => 'BannerStop';
}

/// The error locations of a failed call, in form order. First come the fields
/// and cells that show their messages, as [ValidationErrors.inOrder] gives
/// them, each location once. Then the banner, if it lists a message that no
/// field or cell shows. Then the locations of such messages that the form still
/// has, such as the table part of «Додайте хоча б один товар»: the message is
/// in the banner, so the banner comes first and the next step puts the keyboard
/// into the table.
class ErrorStops {
  const ErrorStops._(this.stops, this.count);

  /// The locations of [errors] in the form [order]. [unshown] are the messages
  /// that have a place in the order, but no field or cell of the form shows
  /// them (a row of a matrix no cell shows); they go to the banner. An error
  /// without a single field message (a rejection, a rule of the whole document)
  /// yields the banner alone.
  factory ErrorStops.of(
    ValidationErrors errors,
    FormOrder order, {
    Iterable<ValidationError> unshown = const [],
  }) {
    final hidden = unshown.toSet();
    final shown = <ErrorStop>[];
    final later = <ErrorStop>[];
    var banner = errors.isEmpty || errors.general.isNotEmpty;
    for (final e in errors.inOrder(order)) {
      final stop = stopOf(e, order);
      if (order.contains(e) && !hidden.contains(e) && stop != null) {
        shown.add(stop);
      } else {
        banner = true;
        if (stop != null && !hidden.contains(e)) later.add(stop);
      }
    }
    final stops = <ErrorStop>[];
    for (final s in [...shown, if (banner) const BannerStop(), ...later]) {
      if (!stops.contains(s)) stops.add(s);
    }
    return ErrorStops._(stops, errors.distinctCount);
  }

  /// The places, first to last; never empty.
  final List<ErrorStop> stops;

  /// How many different messages there are ([ValidationErrors.distinctCount]):
  /// zero for an error without field messages.
  final int count;

  ErrorStop get first => stops.first;

  int get length => stops.length;

  /// The index of the place after [at] ([forward]) or before it, round the
  /// end; the first place when there was none yet.
  int step(int? at, {bool forward = true}) {
    if (at == null || at < 0 || at >= stops.length) {
      return forward ? 0 : stops.length - 1;
    }
    final n = stops.length;
    return (at + (forward ? 1 : n - 1)) % n;
  }

  /// The location of [e] in a form of [order]; `null` if none (a message about
  /// the whole object, or a field or a table part the form does not have). A
  /// column the table part does not have leads to its row.
  static ErrorStop? stopOf(ValidationError e, FormOrder order) {
    final table = e.table;
    if (table != null) {
      final columns = order.tables[table];
      if (columns == null) return null;
      final column = e.column;
      return CellStop(
        table,
        row: e.row,
        column: column != null && columns.contains(column) ? column : null,
      );
    }
    final field = e.headerField;
    if (field == null) return null;
    if (order.fields.contains(field)) return FieldStop(field);
    // «goods»: a rule of the whole table part
    if (order.tables.containsKey(field)) return CellStop(field);
    return null;
  }
}
