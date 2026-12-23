/// What a collapsed row card shows: which columns of a grid make up its title,
/// the amount on the right, the second line and the state.
///
/// The rule reads only what a column says about itself ([RowCardColumn]: the
/// kind of its value, whether it is required, `summary`, the role of a name,
/// whether the footer totals it, an explicit place) and never the code of a
/// document, a catalog or a column, so a type of a module switched on at run
/// time gets its cards with no change in the client. Both grid engines
/// (`DenseTable` and `TableSectionGrid`) describe their columns with
/// [RowCardColumn] and take the same [RowCardSpec].
library;

/// What the value of a column is, as far as a card cares.
enum RowCardKind {
  /// A reference to a catalog item, a document or an account.
  reference,

  /// An amount of money (a sum, a price).
  money,

  /// Any other number: a quantity, a rate, a count.
  number,

  /// A date or a month.
  date,

  /// Text, a choice of an enumeration, a flag, anything else.
  text,
}

/// Where a column goes in a collapsed card when the grid specifies it; [auto]
/// leaves it to the rule of [RowCardSpec.of].
enum RowCardPlace {
  /// Placed by the rule.
  auto,

  /// A part of the title (the number and the date of a document).
  title,

  /// The amount on the right.
  amount,

  /// A part of the second line.
  detail,

  /// The state of the row (posted, marked for deletion, an error): an
  /// icon the grid draws itself, given to the card as its `status`.
  state,

  /// Never in a collapsed card (it stays in the expanded one).
  hidden,
}

/// A grid column as a card sees it. Each engine fills it from its own column
/// type (`GridColumn`, a field of a tabular section) and the metadata.
class RowCardColumn {
  const RowCardColumn({
    required this.label,
    this.id,
    this.kind = RowCardKind.text,
    this.required = false,
    this.summary = false,
    this.title = false,
    this.total = false,
    this.place = RowCardPlace.auto,
  });

  /// The column label (for screen readers and failure messages).
  final String label;

  /// The name of the column in the semantics tree, if it has one. The card
  /// gives the part that shows it the node `<row>/<id>` (or the one the engine
  /// builds with `RowCard.cellId`).
  final String? id;

  final RowCardKind kind;

  /// Required by the metadata (or by the state of the object).
  final bool required;

  /// The field belongs to the short description of the object
  /// (`FieldMeta.summary`).
  final bool summary;

  /// The column names the row: the role of a name, `presentation`, the
  /// number and the date of a document.
  final bool title;

  /// Whether the grid footer totals this column.
  final bool total;

  /// An explicit place; [RowCardPlace.auto] leaves it to the rule.
  final RowCardPlace place;
}

/// One part of a card line: the text of [column] and the separator before it
/// (`' · '` between the parts, `' × '` between a quantity and its price,
/// nothing before the first one).
class RowCardPart {
  const RowCardPart(this.column, this.text, {this.separator = ''});

  /// Index of the column in [RowCardSpec.columns].
  final int column;
  final String text;
  final String separator;

  @override
  bool operator ==(Object other) =>
      other is RowCardPart &&
      other.column == column &&
      other.text == text &&
      other.separator == separator;

  @override
  int get hashCode => Object.hash(column, text, separator);

  @override
  String toString() => '$separator$text';
}

/// The texts of one row in its card ([RowCardSpec.contentOf]).
class RowCardContent {
  const RowCardContent({
    this.title = const [],
    this.amount,
    this.detail = const [],
  });

  final List<RowCardPart> title;

  /// `null` if the card has no amount or the row's amount is empty.
  final RowCardPart? amount;
  final List<RowCardPart> detail;

  /// The title as one line of text.
  String get titleText => title.join();

  /// The second line as one line of text.
  String get detailText => detail.join();

  String get amountText => amount?.text ?? '';
}

/// Which columns make a collapsed card. Built once per set of columns by
/// [RowCardSpec.of], a pure function; the texts of a row come from [contentOf].
class RowCardSpec {
  const RowCardSpec._({
    required this.columns,
    required this.title,
    required this.amount,
    required this.detail,
    required this.state,
    required this.rowNumber,
  });

  /// The most columns of the second line.
  static const maxDetail = 3;

  /// The most columns of a title made of columns marked [RowCardColumn.title]
  /// (the number and the date of a document); an explicit
  /// [RowCardPlace.title] is never cut.
  static const maxTitle = 2;

  /// The rule, in this order:
  ///
  /// * an explicit [RowCardColumn.place] wins;
  /// * **title**: the columns marked [RowCardColumn.title] (at most
  ///   [maxTitle]); if there are none, whichever of these comes first: the
  ///   first required reference, the first reference, the first text column,
  ///   the first column;
  /// * **amount**: the last money column that the footer totals («Усього»), or
  ///   without one the last money column; never a column of the title;
  /// * **second line**: up to [maxDetail] of the remaining columns that are
  ///   required or `summary`, in the order of the model; if there are none, the
  ///   remaining columns in order;
  /// * **state**: only the columns placed there explicitly;
  /// * [rowNumber]: the card shows the number of the row (a tabular section,
  ///   the «№» column).
  factory RowCardSpec.of(
    List<RowCardColumn> columns, {
    bool rowNumber = false,
  }) {
    final n = columns.length;
    bool placed(int i, RowCardPlace p) => columns[i].place == p;
    bool free(int i) => placed(i, RowCardPlace.auto);
    final all = List<int>.generate(n, (i) => i);

    // Title.
    var title = [
      for (final i in all)
        if (placed(i, RowCardPlace.title)) i,
    ];
    if (title.isEmpty) {
      title = [
        for (final i in all)
          if (free(i) && columns[i].title) i,
      ].take(maxTitle).toList();
    }
    if (title.isEmpty) {
      bool isRef(int i) => columns[i].kind == RowCardKind.reference;
      final first = [
        for (final test in <bool Function(int)>[
          (i) => isRef(i) && columns[i].required,
          isRef,
          (i) => columns[i].kind == RowCardKind.text,
          (i) => columns[i].kind != RowCardKind.money,
          (_) => true,
        ])
          ...all.where((i) => free(i) && test(i)).take(1),
      ];
      if (first.isNotEmpty) title = [first.first];
    }

    // Amount.
    int? amount;
    for (final i in all) {
      if (placed(i, RowCardPlace.amount)) amount = i;
    }
    if (amount == null) {
      final money = [
        for (final i in all)
          if (free(i) &&
              !title.contains(i) &&
              columns[i].kind == RowCardKind.money)
            i,
      ];
      final totalled = money.where((i) => columns[i].total);
      amount = totalled.isNotEmpty
          ? totalled.last
          : (money.isNotEmpty ? money.last : null);
    }

    // Second line.
    final explicit = [
      for (final i in all)
        if (placed(i, RowCardPlace.detail)) i,
    ];
    final rest = [
      for (final i in all)
        if (free(i) && !title.contains(i) && i != amount) i,
    ];
    final important = [
      for (final i in rest)
        if (columns[i].required || columns[i].summary) i,
    ];
    final auto = important.isNotEmpty ? important : rest;
    final detail = [
      ...explicit.take(maxDetail),
      ...auto.take(maxDetail - explicit.length.clamp(0, maxDetail)),
    ]..sort();

    return RowCardSpec._(
      columns: List.unmodifiable(columns),
      title: List.unmodifiable(title),
      amount: amount,
      detail: List.unmodifiable(detail),
      state: List.unmodifiable([
        for (final i in all)
          if (placed(i, RowCardPlace.state)) i,
      ]),
      rowNumber: rowNumber,
    );
  }

  /// The columns the spec was built from.
  final List<RowCardColumn> columns;

  /// Indices (into [columns]) of the title, in order.
  final List<int> title;

  /// Index of the column with the amount on the right; `null` for none.
  final int? amount;

  /// Indices of the second line, in the order of the model.
  final List<int> detail;

  /// Indices of the state columns; the engine draws them as the card's
  /// `status`.
  final List<int> state;

  /// Whether the card shows the number of its row.
  final bool rowNumber;

  /// The texts of a row whose column `i` reads [valueOf]`(i)`. Empty values are
  /// left out, the parts of a line are joined by `' · '`, and a number right
  /// before a money column on the second line reads as «2 × 150,00» (a quantity
  /// and its price).
  RowCardContent contentOf(String Function(int column) valueOf) {
    List<RowCardPart> line(List<int> indices, {bool product = false}) {
      final out = <RowCardPart>[];
      int? previous;
      for (final i in indices) {
        final text = valueOf(i).trim();
        if (text.isEmpty) continue;
        final times =
            product &&
            previous != null &&
            columns[previous].kind == RowCardKind.number &&
            columns[i].kind == RowCardKind.money;
        out.add(
          RowCardPart(
            i,
            text,
            separator: out.isEmpty ? '' : (times ? ' × ' : ' · '),
          ),
        );
        previous = i;
      }
      return out;
    }

    final amountText = amount == null ? '' : valueOf(amount!).trim();
    return RowCardContent(
      title: line(title),
      amount: amountText.isEmpty ? null : RowCardPart(amount!, amountText),
      detail: line(detail, product: true),
    );
  }
}
