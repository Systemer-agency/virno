import 'dart:convert';

import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import 'migration_models.dart';

/// The accountant's choices, sent with every call (`sheets`, `accounts`,
/// `options` of `MigrationInput`).
class MigrationChoices {
  const MigrationChoices({
    this.kinds = const {},
    this.columns = const {},
    this.accounts = const {},
    this.skipped = const {},
    this.taxes = const {},
    this.update = MigrationUpdate.fillEmpty,
    this.createMissing = true,
    this.replaceBalances = false,
  });

  /// `(file, sheet)` → kind.
  final Map<(int, int), String> kinds;

  /// `(file, sheet)` → field → column number (from 1).
  final Map<(int, int), Map<String, int>> columns;

  /// Account of the file → our account.
  final Map<String, String> accounts;

  /// Accounts of the file not to transfer.
  final Set<String> skipped;

  /// Account of the file → tax code.
  final Map<String, String> taxes;
  final MigrationUpdate update;
  final bool createMissing;
  final bool replaceBalances;

  MigrationChoices copyWith({
    Map<(int, int), String>? kinds,
    Map<(int, int), Map<String, int>>? columns,
    Map<String, String>? accounts,
    Set<String>? skipped,
    Map<String, String>? taxes,
    MigrationUpdate? update,
    bool? createMissing,
    bool? replaceBalances,
  }) => MigrationChoices(
    kinds: kinds ?? this.kinds,
    columns: columns ?? this.columns,
    accounts: accounts ?? this.accounts,
    skipped: skipped ?? this.skipped,
    taxes: taxes ?? this.taxes,
    update: update ?? this.update,
    createMissing: createMissing ?? this.createMissing,
    replaceBalances: replaceBalances ?? this.replaceBalances,
  );

  List<JsonMap> get sheetsParam {
    final keys = {...kinds.keys, ...columns.keys};
    return [
      for (final k in keys)
        {
          'file': k.$1,
          'sheet': k.$2,
          'kind': ?kinds[k],
          if (columns[k] case final cols? when cols.isNotEmpty) 'columns': cols,
        },
    ];
  }

  List<JsonMap> get accountsParam {
    final froms = {...accounts.keys, ...skipped, ...taxes.keys};
    return [
      for (final f in froms)
        {
          'from': f,
          if (skipped.contains(f)) 'skip': true else 'to': ?accounts[f],
          if (taxes[f] case final tax? when !skipped.contains(f))
            'sub': {'tax': tax},
        },
    ];
  }
}

/// Typed calls of `migration.*`.
class MigrationApi {
  const MigrationApi(this.rpc);

  final Rpc rpc;

  List<JsonMap> _files(List<MigrationFile> files) => [
    for (final f in files) {'name': f.name, 'content': base64Encode(f.bytes)},
  ];

  JsonMap _params(
    String org,
    String? date,
    List<MigrationFile> files,
    MigrationChoices c,
  ) {
    final accounts = c.accountsParam
        .where((a) => a.containsKey('to') || a.containsKey('skip'))
        .toList();
    return {
      'org': org,
      'date': ?date,
      'files': _files(files),
      if (c.sheetsParam.isNotEmpty) 'sheets': c.sheetsParam,
      if (accounts.isNotEmpty) 'accounts': accounts,
      'options': {
        'update': c.update.wire,
        'createMissing': c.createMissing,
        'replaceBalances': c.replaceBalances,
      },
    };
  }

  Future<List<AnalyzedFile>> analyze({
    required String org,
    required List<MigrationFile> files,
    MigrationChoices choices = const MigrationChoices(),
  }) async {
    final r = asJsonMap(
      await rpc.call('migration.analyze', {
        'org': org,
        'files': _files(files),
        if (choices.sheetsParam.isNotEmpty) 'sheets': choices.sheetsParam,
      }),
      'migration.analyze',
    );
    return [
      for (final f in JsonReader(r).mapList('files')) AnalyzedFile.fromJson(f),
    ];
  }

  Future<MigrationReport> preview({
    required String org,
    required String? date,
    required List<MigrationFile> files,
    required MigrationChoices choices,
  }) async => MigrationReport.fromJson(
    asJsonMap(
      await rpc.call('migration.preview', _params(org, date, files, choices)),
      'migration.preview',
    ),
  );

  /// Runs the migration of plan [expectedHash] (its preview) and returns the
  /// migration journal record it wrote.
  Future<MigrationBatch> import({
    required String org,
    required String? date,
    required List<MigrationFile> files,
    required MigrationChoices choices,
    required String expectedHash,
  }) async => MigrationBatch.fromJson(
    asJsonMap(
      await rpc.call('migration.import', {
        ..._params(org, date, files, choices),
        'expectedHash': expectedHash,
      }),
      'migration.import',
    ),
  );

  Future<List<MigrationBatch>> batches(String org) async {
    final r = asJsonMap(
      await rpc.call('migration.batch.list', {'org': org}),
      'migration.batch.list',
    );
    return [
      for (final b in JsonReader(r).mapList('items'))
        MigrationBatch.fromJson(b),
    ];
  }

  /// `{fileName, bytes}` of the XLSX template.
  Future<({String fileName, List<int> bytes})> template() async {
    final r = JsonReader(
      asJsonMap(
        await rpc.call('migration.template.get', {}),
        'migration.template.get',
      ),
    );
    return (
      fileName: r.stringOr('fileName', 'template.xlsx'),
      bytes: base64Decode(r.stringOr('base64', '')),
    );
  }
}

final migrationApiProvider = Provider<MigrationApi>(
  (ref) => MigrationApi(ref.watch(rpcProvider)),
);

/// Opens the platform dialog for several files (browser file input on web,
/// GTK dialog on Linux).
typedef MigrationPicker = Future<List<MigrationFile>> Function();

Future<List<MigrationFile>> pickMigrationFiles() async {
  final files = await openFiles(
    acceptedTypeGroups: const [
      XTypeGroup(
        label: 'Таблиці BAS / 1С (*.xlsx, *.csv)',
        extensions: ['xlsx', 'csv', 'txt'],
      ),
      XTypeGroup(label: 'Усі файли'),
    ],
    confirmButtonText: 'Додати',
  );
  return [
    for (final f in files)
      MigrationFile(name: f.name, bytes: await f.readAsBytes()),
  ];
}

/// Overridden in tests with in-memory files.
final migrationPickerProvider = Provider<MigrationPicker>(
  (ref) => pickMigrationFiles,
);
