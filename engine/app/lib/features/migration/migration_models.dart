import 'dart:typed_data';

import '../../core/json.dart';

/// A file added to the migration.
class MigrationFile {
  const MigrationFile({required this.name, required this.bytes});

  final String name;
  final Uint8List bytes;

  /// `12,4 КБ`.
  String get sizeLabel {
    final n = bytes.length;
    if (n < 1024) return '$n Б';
    final kb = n * 10 ~/ 1024;
    if (kb < 10240) return '${kb ~/ 10},${kb % 10} КБ';
    final mb = n * 10 ~/ (1024 * 1024);
    return '${mb ~/ 10},${mb % 10} МБ';
  }

  /// The format by the first bytes, as the server recognizes it.
  String get formatLabel {
    if (bytes.isEmpty) return 'порожній';
    if (bytes.length >= 2 && bytes[0] == 0x50 && bytes[1] == 0x4B) {
      return 'XLSX';
    }
    if (bytes.length >= 2 && bytes[0] == 0xD0 && bytes[1] == 0xCF) {
      return 'XLS';
    }
    if (bytes.length >= 6 &&
        String.fromCharCodes(bytes.sublist(0, 6)) == 'MOXCEL') {
      return 'MXL';
    }
    return 'CSV / текст';
  }
}

/// An error or a warning of the migration.
class MigrationIssue {
  const MigrationIssue({
    required this.code,
    required this.message,
    this.file,
    this.row,
    this.account,
    this.column,
  });

  factory MigrationIssue.fromJson(JsonMap j) {
    final r = JsonReader(j);
    return MigrationIssue(
      code: r.stringOr('code', ''),
      message: r.stringOr('message', ''),
      file: r.optString('file'),
      row: r.optInt('row'),
      account: r.optString('account'),
      column: r.optString('column'),
    );
  }

  final String code;
  final String message;
  final String? file;
  final int? row;
  final String? account;
  final String? column;
}

/// A column of a recognized sheet.
class SheetColumn {
  const SheetColumn({
    required this.index,
    required this.header,
    this.field,
    this.fieldLabel,
  });

  factory SheetColumn.fromJson(JsonMap j) {
    final r = JsonReader(j);
    return SheetColumn(
      index: r.intOr('index', 0),
      header: r.stringOr('header', ''),
      field: r.optString('field'),
      fieldLabel: r.optString('fieldLabel'),
    );
  }

  final int index;
  final String header;
  final String? field;
  final String? fieldLabel;
}

/// A recognized sheet of a file.
class AnalyzedSheet {
  const AnalyzedSheet({
    required this.sheet,
    required this.title,
    required this.kind,
    required this.kindLabel,
    required this.rowCount,
    required this.columns,
    required this.sample,
    required this.errors,
    this.fields = const [],
    this.account,
    this.period,
    this.orgName,
    this.levels = const [],
    this.levelNames = const [],
  });

  factory AnalyzedSheet.fromJson(JsonMap j) {
    final r = JsonReader(j);
    final period = r.optMap('period');
    return AnalyzedSheet(
      sheet: r.intOr('sheet', 0),
      title: r.stringOr('title', ''),
      kind: r.optString('kind'),
      kindLabel: r.optString('kindLabel'),
      rowCount: r.intOr('rowCount', 0),
      columns: [for (final c in r.mapList('columns')) SheetColumn.fromJson(c)],
      sample: [
        for (final row in r.list('sample'))
          [for (final c in asJsonList(row)) c?.toString() ?? ''],
      ],
      errors: [for (final e in r.mapList('errors')) MigrationIssue.fromJson(e)],
      fields: [
        for (final f in r.mapList('fields'))
          (
            field: JsonReader(f).stringOr('field', ''),
            label: JsonReader(f).stringOr('label', ''),
          ),
      ],
      account: r.optString('account'),
      period: period == null
          ? null
          : '${JsonReader(period).stringOr('from', '')} – '
                '${JsonReader(period).stringOr('to', '')}',
      orgName: r.optString('orgName'),
      levels: [for (final l in r.list('levels')) l?.toString() ?? ''],
      levelNames: r.stringList('levelNames'),
    );
  }

  final int sheet;
  final String title;
  final String? kind;
  final String? kindLabel;
  final int rowCount;
  final List<SheetColumn> columns;
  final List<List<String>> sample;
  final List<MigrationIssue> errors;

  /// The kind's fields, for choosing a column's field.
  final List<({String field, String label})> fields;
  final String? account;
  final String? period;
  final String? orgName;
  final List<String> levels;
  final List<String> levelNames;

  bool get isOsv => kind == 'trial_balance';
}

/// A file as the server read it.
class AnalyzedFile {
  const AnalyzedFile({
    required this.name,
    required this.format,
    required this.encoding,
    required this.errors,
    required this.sheets,
  });

  factory AnalyzedFile.fromJson(JsonMap j) {
    final r = JsonReader(j);
    return AnalyzedFile(
      name: r.stringOr('name', ''),
      format: r.optString('format'),
      encoding: r.optString('encoding'),
      errors: [for (final e in r.mapList('errors')) MigrationIssue.fromJson(e)],
      sheets: [for (final s in r.mapList('sheets')) AnalyzedSheet.fromJson(s)],
    );
  }

  final String name;
  final String? format;
  final String? encoding;
  final List<MigrationIssue> errors;
  final List<AnalyzedSheet> sheets;
}

/// A row of a catalog sheet or an object created from a balance.
class MigrationItem {
  const MigrationItem({
    required this.file,
    required this.row,
    required this.type,
    required this.action,
    required this.source,
    required this.name,
    this.matchedBy,
    this.changes = const [],
    this.conflicts = const [],
    this.message,
  });

  factory MigrationItem.fromJson(JsonMap j) {
    final r = JsonReader(j);
    return MigrationItem(
      file: r.stringOr('file', ''),
      row: r.intOr('row', 0),
      type: r.stringOr('type', ''),
      action: r.stringOr('action', ''),
      source: r.stringOr('source', ''),
      name: r.stringOr('name', ''),
      matchedBy: r.optString('matchedBy'),
      changes: [
        for (final c in r.mapList('changes'))
          '${JsonReader(c).stringOr('label', '')}: '
              '${JsonReader(c).optString('text') ?? _text(c['to'])}',
      ],
      conflicts: [
        for (final c in r.mapList('conflicts'))
          '${JsonReader(c).stringOr('label', '')}: у файлі «${_text(c['file'])}», '
              'у базі «${_text(c['base'])}»',
      ],
      message: r.optString('message'),
    );
  }

  final String file;
  final int row;
  final String type;
  final String action;
  final String source;
  final String name;
  final String? matchedBy;
  final List<String> changes;
  final List<String> conflicts;
  final String? message;
}

String _text(Object? v) => switch (v) {
  null => '',
  true => 'Так',
  false => 'Ні',
  _ => v.toString(),
};

/// A line of the account map.
class AccountLine {
  const AccountLine({
    required this.from,
    required this.rule,
    required this.dr,
    required this.cr,
    this.fromName,
    this.to,
    this.tax,
  });

  factory AccountLine.fromJson(JsonMap j) {
    final r = JsonReader(j);
    return AccountLine(
      from: r.stringOr('from', ''),
      fromName: r.optString('fromName'),
      to: r.optString('to'),
      rule: r.stringOr('rule', ''),
      tax: r.optMap('sub')?['tax']?.toString(),
      dr: r.stringOr('dr', '0'),
      cr: r.stringOr('cr', '0'),
    );
  }

  final String from;
  final String? fromName;
  final String? to;
  final String rule;
  final String? tax;
  final String dr;
  final String cr;
}

/// A balance of our account in the documents.
class AccountTotal {
  const AccountTotal({
    required this.account,
    required this.dr,
    required this.cr,
    this.qty,
  });

  factory AccountTotal.fromJson(JsonMap j) {
    final r = JsonReader(j);
    return AccountTotal(
      account: r.stringOr('account', ''),
      dr: r.stringOr('dr', '0'),
      cr: r.stringOr('cr', '0'),
      qty: r.optString('qty'),
    );
  }

  final String account;
  final String dr;
  final String cr;
  final String? qty;
}

/// A document of the migration.
class MigrationDoc {
  const MigrationDoc({
    required this.type,
    required this.action,
    this.id,
    this.number,
    this.added = const [],
    this.replaced = const [],
  });

  factory MigrationDoc.fromJson(JsonMap j) {
    final r = JsonReader(j);
    final a = JsonReader(r.mapOr('accounts'));
    return MigrationDoc(
      type: r.stringOr('type', ''),
      action: r.stringOr('action', ''),
      id: r.optString('id'),
      number: r.optString('number'),
      added: a.stringList('added'),
      replaced: a.stringList('replaced'),
    );
  }

  final String type;
  final String action;
  final String? id;
  final String? number;
  final List<String> added;
  final List<String> replaced;

  String get typeLabel => type == 'assets.opening'
      ? 'Введення залишків необоротних активів'
      : 'Введення залишків';
}

/// Counts of one object type.
class TypeCounts {
  const TypeCounts(this.create, this.update, this.match, this.duplicate);

  final int create;
  final int update;
  final int match;
  final int duplicate;
}

/// The report of `migration.preview` / `migration.import`.
class MigrationReport {
  const MigrationReport({
    required this.counts,
    required this.errorCount,
    required this.warningCount,
    required this.conflictCount,
    required this.items,
    required this.accountMap,
    required this.dr,
    required this.cr,
    required this.difference,
    required this.accounts,
    required this.documents,
    required this.errors,
    required this.warnings,
    required this.hash,
  });

  factory MigrationReport.fromJson(JsonMap j) {
    final r = JsonReader(j);
    final s = r.mapOr('summary');
    final b = JsonReader(r.mapOr('balances'));
    final sr = JsonReader(s);
    return MigrationReport(
      counts: typeCountsOf(s),
      errorCount: sr.intOr('errors', 0),
      warningCount: sr.intOr('warnings', 0),
      conflictCount: sr.intOr('conflicts', 0),
      items: [for (final i in r.mapList('items')) MigrationItem.fromJson(i)],
      accountMap: [
        for (final a in r.mapList('accountMap')) AccountLine.fromJson(a),
      ],
      dr: b.stringOr('dr', '0'),
      cr: b.stringOr('cr', '0'),
      difference: b.stringOr('difference', '0'),
      accounts: [
        for (final a in b.mapList('accounts')) AccountTotal.fromJson(a),
      ],
      documents: [
        for (final d in b.mapList('documents')) MigrationDoc.fromJson(d),
      ],
      errors: [for (final e in r.mapList('errors')) MigrationIssue.fromJson(e)],
      warnings: [
        for (final w in r.mapList('warnings')) MigrationIssue.fromJson(w),
      ],
      hash: r.stringOr('hash', ''),
    );
  }

  final Map<String, TypeCounts> counts;
  final int errorCount;
  final int warningCount;
  final int conflictCount;
  final List<MigrationItem> items;
  final List<AccountLine> accountMap;
  final String dr;
  final String cr;
  final String difference;
  final List<AccountTotal> accounts;
  final List<MigrationDoc> documents;
  final List<MigrationIssue> errors;
  final List<MigrationIssue> warnings;
  final String hash;

  int get created => counts.values.fold(0, (s, c) => s + c.create);
  int get matched => counts.values.fold(0, (s, c) => s + c.match + c.update);

  /// The import report for this plan: `migration.import` returns the journal
  /// record it wrote ([batch]: what was created and matched, and the documents
  /// saved), and the rest comes from this preview, whose plan the import found
  /// unchanged (`expectedHash`).
  MigrationReport imported(MigrationBatch batch) {
    MigrationDoc? planned(String type) =>
        documents.where((d) => d.type == type).firstOrNull;
    return MigrationReport(
      counts: batch.counts,
      errorCount: batch.errorCount,
      warningCount: batch.warningCount,
      conflictCount: batch.conflictCount,
      items: items,
      accountMap: accountMap,
      dr: dr,
      cr: cr,
      difference: difference,
      accounts: accounts,
      documents: [
        for (final d in batch.documents)
          MigrationDoc(
            type: d.type,
            action: planned(d.type)?.action ?? '',
            id: d.id,
            number: d.number,
            added: planned(d.type)?.added ?? const [],
            replaced: planned(d.type)?.replaced ?? const [],
          ),
      ],
      errors: errors,
      warnings: warnings,
      hash: hash,
    );
  }
}

/// The counts by object type of a summary (`MigrationSummary`).
Map<String, TypeCounts> typeCountsOf(JsonMap summary) {
  final counts = <String, TypeCounts>{};
  for (final e in summary.entries) {
    if (e.value is Map) {
      final c = JsonReader(asJsonMap(e.value));
      counts[e.key] = TypeCounts(
        c.intOr('create', 0),
        c.intOr('update', 0),
        c.intOr('match', 0),
        c.intOr('duplicate', 0),
      );
    }
  }
  return counts;
}

/// A migration journal record (from `migration.batch.list`, and the response of
/// `migration.import`).
class MigrationBatch {
  const MigrationBatch({
    required this.at,
    required this.user,
    required this.date,
    required this.files,
    this.id = '',
    this.counts = const {},
    this.errorCount = 0,
    this.warningCount = 0,
    this.conflictCount = 0,
    this.documents = const [],
  });

  factory MigrationBatch.fromJson(JsonMap j) {
    final r = JsonReader(j);
    final s = r.mapOr('summary');
    final sr = JsonReader(s);
    return MigrationBatch(
      id: r.stringOr('id', ''),
      at: r.stringOr('at', ''),
      user: JsonReader(r.mapOr('user')).stringOr('name', ''),
      date: r.optString('date'),
      files: [
        for (final f in r.mapList('files')) JsonReader(f).stringOr('name', ''),
      ],
      counts: typeCountsOf(s),
      errorCount: sr.intOr('errors', 0),
      warningCount: sr.intOr('warnings', 0),
      conflictCount: sr.intOr('conflicts', 0),
      documents: [
        for (final d in r.mapList('documents'))
          (
            type: JsonReader(d).stringOr('type', ''),
            id: JsonReader(d).optString('id'),
            number: JsonReader(d).optString('number'),
          ),
      ],
    );
  }

  final String id;
  final String at;
  final String user;
  final String? date;
  final List<String> files;

  /// What the migration created and matched, by object type.
  final Map<String, TypeCounts> counts;
  final int errorCount;
  final int warningCount;
  final int conflictCount;

  /// The balance documents it saved.
  final List<({String type, String? id, String? number})> documents;
}

/// Labels of the object types of the summary.
const migrationTypeLabels = <String, String>{
  'counterparty': 'Контрагенти',
  'contract': 'Договори',
  'item': 'Номенклатура',
  'unit': 'Одиниці виміру',
  'warehouse': 'Склади',
  'person': 'Фізичні особи',
  'employee': 'Працівники',
  'division': 'Підрозділи',
  'position': 'Посади',
  'fixed_asset': 'Необоротні активи',
  'bank_account': 'Банківські рахунки',
  'cash_desk': 'Каси',
};

/// Labels for the actions on an item.
const migrationActionLabels = <String, String>{
  'create': 'Буде створено',
  'update': 'Зіставлено й доповнено',
  'match': 'Зіставлено',
  'duplicate': 'Дублікат у файлі',
  'skip': 'Пропущено',
  'error': 'Помилка',
};

/// Labels of the account map rules.
const migrationRuleLabels = <String, String>{
  'same': 'Той самий',
  'parent': 'Рахунок вищого рівня',
  'tax': 'Рахунок податку з довідника',
  'user': 'Вказано вручну',
  'skip': 'Не переносити',
  'error': 'Помилка',
};

/// Kinds of tables (`sheets[].kind`) for the choice in the wizard.
const migrationSheetKinds = <String, String>{
  'counterparties': 'Контрагенти',
  'contracts': 'Договори',
  'items': 'Номенклатура',
  'warehouses': 'Склади',
  'persons': 'Фізичні особи',
  'employees': 'Працівники',
  'fixed_assets': 'Основні засоби і НМА',
  'bank_accounts': 'Банківські рахунки організації',
  'balances': 'Залишки (одна таблиця)',
  'trial_balance': 'ОСВ по рахунку',
  'turnovers': 'Обороти доходів і витрат з 1 січня',
  'cash_flows': 'Рух грошових коштів з 1 січня',
  'equity': 'Зміни власного капіталу з 1 січня',
  'skip': 'Не переносити',
};

/// Taxes of 641 / 642 / 65х for the choice in the account map.
const migrationTaxes = <String, String>{
  'pdfo': 'ПДФО',
  'military_levy': 'Військовий збір',
  'esv': 'ЄСВ',
  'vat': 'ПДВ',
  'profit_tax': 'Податок на прибуток',
};
