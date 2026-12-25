import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import '../auth/auth_controller.dart';
import '../auth/auth_models.dart';
import '../auth/server_admin.dart';
import 'offsite_copies.dart';

// DemoVolume, the volume of a demo database (`infobase.create {volume}`), is
// generated: the client offers [DemoVolume.full] and [DemoVolume.off]
// («Короткий приклад», the story of one year).
export '../../core/models/server_enums.g.dart' show DemoVolume;

/// A database («інформаційна база»): one SQLite file in the data directory
/// (`infobase.list`).
class BaseInfo {
  const BaseInfo({
    required this.id,
    required this.name,
    this.template,
    this.templateYear,
    this.createdAt,
    this.lastOpenedAt,
    this.sizeBytes,
    this.seeding,
    this.upgradeState,
    this.upgradeMessage,
    this.upgradeLeft = const [],
  });

  factory BaseInfo.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final seeding = r.optMap('seeding');
    final upgrade = r.optMap('upgrade');
    return BaseInfo(
      id: r.requireString('id'),
      name: r.stringOr('name', r.requireString('id')),
      template: r.optString('template'),
      templateYear: r.optInt('templateYear'),
      createdAt: DateTime.tryParse(r.stringOr('createdAt', '')),
      lastOpenedAt: DateTime.tryParse(r.stringOr('lastOpenedAt', '')),
      sizeBytes: r.optInt('sizeBytes'),
      seeding: seeding == null ? null : BaseSeeding.fromJson(seeding),
      upgradeState: upgrade == null
          ? null
          : UpgradeState.parse(JsonReader(upgrade).optString('state')),
      upgradeMessage: upgrade == null
          ? null
          : JsonReader(upgrade).optString('message'),
      upgradeLeft: upgrade == null
          ? const []
          : JsonReader(upgrade).stringList('left'),
    );
  }

  final String id;
  final String name;

  /// What the server does with the database after starting, following a program
  /// update (`upgrade.state` of `infobase.list`): waiting or upgrading means
  /// «оновлюється після оновлення програми», reclosing means its months are
  /// being closed again; `null` means nothing.
  final UpgradeState? upgradeState;

  /// A user-facing message about what the server is doing or did with the
  /// database after starting (`upgrade.message`): «Програма перезакриває місяці
  /// після оновлення: закрито травень 2025 (2 з 19)».
  final String? upgradeMessage;

  /// The months the server left to the accountant after an update, each
  /// with its reason and what to do (`upgrade.left`): «ТОВ «Альфа»,
  /// жовтень 2026: норма … — закрийте їх у «Закритті періоду»».
  final List<String> upgradeLeft;

  /// The database is waiting for its upgrade or being upgraded, so its calls
  /// wait.
  bool get upgrading => switch (upgradeState) {
    UpgradeState.waiting || UpgradeState.upgrading => true,
    UpgradeState.reclosing ||
    UpgradeState.done ||
    UpgradeState.failed ||
    null => false,
  };

  /// The server is still working on the database after starting (upgrading it
  /// or re-closing its months), so the database list on the login screen asks
  /// again a little later.
  bool get upgradeRunning =>
      upgrading || upgradeState == UpgradeState.reclosing;

  /// The server left some of the database's months for the accountant
  /// ([upgradeLeft]).
  bool get monthsLeft => upgradeLeft.isNotEmpty;

  /// For a demo database with volume: how far its months are seeded.
  final BaseSeeding? seeding;

  /// Demo data seeding was interrupted; «Дозаповнити демо-дані» finishes it.
  bool get seedingUnfinished => seeding != null && !seeding!.complete;

  /// `empty`, `demo_trade`, `demo_production`, `demo_fop3`.
  final String? template;
  final int? templateYear;
  final DateTime? createdAt;
  final DateTime? lastOpenedAt;
  final int? sizeBytes;

  bool get isDemo => template != null && template!.startsWith('demo');
}

/// The database registry (`infobase.list`). The server has no «current base»:
/// the client itself chooses which database it works in
/// ([clientBaseIdProvider]).
class BaseRegistry {
  const BaseRegistry({required this.bases, this.dataDir, this.offsite});

  factory BaseRegistry.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final offsite = r.optMap('offsite');
    return BaseRegistry(
      bases: [for (final b in r.mapList('bases')) BaseInfo.fromJson(b)],
      dataDir: r.optString('dataDir'),
      offsite: offsite == null ? null : OffsiteCopies.fromJson(offsite),
    );
  }

  final List<BaseInfo> bases;

  /// Data directory as the server shows it (with `~` instead of the home
  /// directory), if it reports one.
  final String? dataDir;

  /// The copies outside the server; only for the program administrator
  /// (`infobase.listAll`).
  final OffsiteCopies? offsite;

  /// The database [id], if the registry lists it.
  BaseInfo? byId(String? id) =>
      id == null ? null : bases.where((b) => b.id == id).firstOrNull;
}

/// A year a demo template can be seeded for (`infobase.template.list` →
/// `periods`): the seeded months and the working period.
class DemoYearPeriod {
  const DemoYearPeriod({
    required this.year,
    this.from,
    this.to,
    this.partial = false,
    this.workingPeriodHint,
    this.label = '',
  });

  factory DemoYearPeriod.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DemoYearPeriod(
      year: int.tryParse('${json['year']}') ?? 0,
      from: r.optString('from'),
      to: r.optString('to'),
      partial: r.boolOr('partial', false),
      workingPeriodHint: r.optString('workingPeriodHint'),
      label: r.stringOr('label', ''),
    );
  }

  final int year;

  /// First and last seeded month (`YYYY-MM`).
  final String? from;
  final String? to;

  /// The current year seeded up to the last finished month.
  final bool partial;

  /// The working period after creation (`YYYY-MM`).
  final String? workingPeriodHint;

  /// What the database will contain, e.g. «2026 рік: січень–вересень …».
  final String label;
}

/// The demo database with volume that a template offers
/// (`infobase.template.list` → `volume`): several years up to yesterday, with
/// hundreds of documents of each kind.
class DemoVolumeOffer {
  const DemoVolumeOffer({
    required this.from,
    required this.through,
    this.workingPeriodHint,
    this.label = '',
    this.documents,
    this.months,
    this.image = false,
  });

  factory DemoVolumeOffer.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final estimate = r.optMap('estimate');
    return DemoVolumeOffer(
      from: r.stringOr('from', ''),
      through: r.stringOr('through', ''),
      workingPeriodHint: r.optString('workingPeriodHint'),
      label: r.stringOr('label', ''),
      documents: estimate == null
          ? null
          : JsonReader(estimate).optInt('documents'),
      months: estimate == null ? null : JsonReader(estimate).optInt('months'),
      image: r.boolOr('image', false),
    );
  }

  /// First month of the calendar (`YYYY-MM`).
  final String from;

  /// The cutoff: yesterday (`YYYY-MM-DD`, or `YYYY-MM` for a whole month).
  final String through;

  /// The working period after creation: the month of the cutoff.
  final String? workingPeriodHint;

  /// «З січня 2025 року: 22 закриті місяці, листопад відкритий до …».
  final String label;
  final int? documents;
  final int? months;

  /// Whether a prebuilt database is shipped; if so, only the months after it
  /// are seeded.
  final bool image;

  Period? get workingPeriod => Period.tryParse(workingPeriodHint);
}

/// How far a demo database with volume is seeded (`infobase.create` /
/// `infobase.demo.extend` → `seeding`, `infobase.list` → `seeding`).
class BaseSeeding {
  const BaseSeeding({
    required this.volume,
    required this.from,
    required this.through,
    required this.cursor,
    required this.complete,
    required this.months,
    required this.monthsDone,
    this.monthEnd = false,
    this.image = false,
  });

  factory BaseSeeding.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return BaseSeeding(
      volume: r.stringOr('volume', DemoVolume.full.wire),
      from: r.stringOr('from', ''),
      through: r.stringOr('through', ''),
      cursor: r.stringOr('cursor', ''),
      complete: r.boolOr('complete', false),
      months: r.optInt('months') ?? 0,
      monthsDone: r.optInt('monthsDone') ?? 0,
      monthEnd: r.boolOr('monthEnd', false),
      image: r.boolOr('image', false),
    );
  }

  /// `FULL` or `SMOKE`.
  final String volume;
  final String from;
  final String through;

  /// The last seeded date (`YYYY-MM-DD`).
  final String cursor;
  final bool complete;
  final int months;
  final int monthsDone;

  /// The days of the cursor's month are seeded and its closing comes next (a
  /// step of `infobase.demo.extend` stops within a month, doing a day, a part
  /// of the month end or the closing at a time).
  final bool monthEnd;

  /// Whether the database started from a prebuilt image.
  final bool image;

  /// The fraction done, 0…1, for the progress bar: the whole months plus the
  /// days of the month in progress.
  double get fraction {
    if (months <= 0) return 0;
    return ((monthsDone + _monthShare) / months).clamp(0, 1).toDouble();
  }

  /// The completed part of the month in progress: its days, or nearly all of it
  /// while its closing runs; 0 when the cursor is at the end of a month.
  double get _monthShare {
    if (complete) return 0;
    final date = DateTime.tryParse(cursor);
    if (date == null || lastMonth == null) return 0;
    final days = DateTime(date.year, date.month + 1, 0).day;
    if (monthEnd) return 0.95;
    if (date.day >= days) return 0;
    return date.day / days;
  }

  /// The last seeded month; `null` right after the setup.
  Period? get lastMonth {
    final date = DateTime.tryParse(cursor);
    final start = Period.tryParse(from);
    if (date == null) return null;
    final p = Period.ofDate(date);
    if (start != null && p.compareTo(start) < 0) return null;
    return p;
  }

  /// «Заповнення демо-даних: березень 2025, день 12 з 31 (2 з 22)»; the
  /// month alone once its last day is done.
  String get progressText {
    final month = lastMonth;
    final step = '($monthsDone з $months)';
    if (complete) return 'Демо-дані заповнено до ${_date(cursor)} $step';
    if (month == null) {
      return 'Заповнення демо-даних: довідники й залишки $step';
    }
    final label = month.label.toLowerCase();
    if (monthEnd) {
      return 'Заповнення демо-даних: $label, закриття місяця $step';
    }
    final date = DateTime.tryParse(cursor);
    final days = month.lastDay.day;
    if (date != null && date.day < days) {
      return 'Заповнення демо-даних: $label, день ${date.day} з $days $step';
    }
    return 'Заповнення демо-даних: $label $step';
  }

  static String _date(String iso) {
    final p = iso.split('-');
    return p.length == 3 ? '${p[2]}.${p[1]}.${p[0]}' : iso;
  }
}

/// The company of a template in three short lines (`infobase.template.list` →
/// `card`): what an accountant who sees the program for the first time
/// chooses by.
class DemoTemplateCard {
  const DemoTemplateCard({
    required this.business,
    required this.taxation,
    required this.suits,
  });

  factory DemoTemplateCard.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DemoTemplateCard(
      business: r.stringOr('business', ''),
      taxation: r.stringOr('taxation', ''),
      suits: r.stringOr('suits', ''),
    );
  }

  /// What the company does: «Оптова торгівля».
  final String business;

  /// Its taxation and whether it pays VAT.
  final String taxation;

  /// Whose work the example resembles and what it shows.
  final String suits;
}

/// Demo template (`infobase.template.list`).
class DemoTemplate {
  const DemoTemplate({
    required this.code,
    required this.label,
    this.description = '',
    this.card,
    this.available = true,
    this.reason,
    this.years = const [],
    this.workingPeriodHint,
    this.defaultYear,
    this.periods = const [],
    this.volume,
  });

  factory DemoTemplate.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final volume = r.optMap('volume');
    final card = r.optMap('card');
    return DemoTemplate(
      code: r.requireString('code'),
      label: r.stringOr('label', r.requireString('code')),
      description: r.stringOr('description', ''),
      card: card == null ? null : DemoTemplateCard.fromJson(card),
      available: r.boolOr('available', true),
      reason: r.optString('reason'),
      years: [
        for (final y in r.list('years'))
          if (int.tryParse('$y') case final int v) v,
      ],
      workingPeriodHint: r.optString('workingPeriodHint'),
      defaultYear: int.tryParse('${json['defaultYear'] ?? ''}'),
      periods: [
        for (final p in r.list('periods'))
          if (p is Map) DemoYearPeriod.fromJson(Map<String, Object?>.from(p)),
      ],
      volume: volume == null ? null : DemoVolumeOffer.fromJson(volume),
    );
  }

  final String code;
  final String label;
  final String description;

  /// The company in three short lines; `null` from an older server (the [label]
  /// and the [description] are shown instead).
  final DemoTemplateCard? card;

  /// `false` for templates of modules that are not implemented yet: shown
  /// inactive with «Буде в наступній версії».
  final bool available;
  final String? reason;
  final List<int> years;

  /// `YYYY-MM` or `YYYY-12` with the year placeholder `{year}`.
  final String? workingPeriodHint;

  /// The year offered first (`defaultYear`: the last finished year), when it
  /// is one of [years].
  final int? defaultYear;

  /// Every offered year with its seeded months (the current year may be
  /// seeded up to the last finished month).
  final List<DemoYearPeriod> periods;

  /// The database with volume, if the template offers one.
  final DemoVolumeOffer? volume;

  /// The year a dialog selects first: [defaultYear], else the last of
  /// [years]; `null` without years.
  int? get initialYear {
    final d = defaultYear;
    if (d != null && years.contains(d)) return d;
    return years.isEmpty ? null : years.last;
  }

  /// The period description of [year], if the server gave one.
  DemoYearPeriod? periodOf(int? year) =>
      periods.where((p) => p.year == year).firstOrNull;

  /// Working period of a database created from the template for [year]: that
  /// year's hint in [periods] (the last seeded month of the current year),
  /// otherwise the template's hint (December of the demo year by default).
  Period workingPeriodFor(int year) {
    final own = Period.tryParse(periodOf(year)?.workingPeriodHint);
    if (own != null && own.year == year) return own;
    final hint = workingPeriodHint?.replaceAll('{year}', '$year');
    final parsed = Period.tryParse(hint);
    if (parsed != null && parsed.year == year) return parsed;
    if (parsed != null && hint != null && hint.length == 7) {
      return Period(year, parsed.month);
    }
    return Period(year, 12);
  }
}

/// Years offered for a demo database: 2025…(current − 1). The current year is
/// never offered, because a seeded current year closes months that have not
/// come yet.
List<int> demoYears(int currentYear) => [
  for (var y = 2025; y <= currentYear - 1; y++) y,
];

/// Templates shown when the server has no `infobase.template.list` yet: only the
/// trading demo of `demo.seed` exists there.
List<DemoTemplate> fallbackDemoTemplates(int currentYear) => [
  DemoTemplate(
    code: 'demo_trade',
    label: 'ТОВ «Приклад Трейд» (торгівля)',
    description:
        'Оптова торгівля, платник ПДВ, ФІФО, загальна система: рік '
        'операцій усіх модулів і закриті місяці.',
    years: demoYears(currentYear),
  ),
  const DemoTemplate(
    code: 'demo_production',
    label: 'ТОВ «Приклад Виробництво»',
    description: 'Виробництво хлібобулочних виробів, платник ПДВ.',
    available: false,
    reason: 'Буде в наступній версії',
  ),
  const DemoTemplate(
    code: 'demo_fop3',
    label: 'ФОП Тестова О. І. (група 3)',
    description: 'Єдиний податок, група 3, 5 %, неплатник ПДВ, послуги.',
    available: false,
    reason: 'Буде в наступній версії',
  ),
];

/// A database backup (`infobase.backup.list`).
class BackupInfo {
  const BackupInfo({required this.file, this.createdAt, this.sizeBytes});

  factory BackupInfo.fromJson(Object? json) {
    if (json is! Map) return BackupInfo(file: '$json');
    final r = JsonReader(asJsonMap(json));
    return BackupInfo(
      file: r.stringOr('file', r.stringOr('name', r.stringOr('path', ''))),
      createdAt: DateTime.tryParse(r.stringOr('createdAt', '')),
      sizeBytes: r.optInt('sizeBytes'),
    );
  }

  final String file;
  final DateTime? createdAt;
  final int? sizeBytes;
}

/// The copies of a database (`infobase.backup.list`), newest first.
class BaseBackups {
  const BaseBackups({required this.files, this.offsite});

  final List<BackupInfo> files;

  /// Its copies outside the server, where the server knows of them.
  final BaseOffsite? offsite;
}

/// The first user of a new database (`infobase.create {firstUser}`).
class FirstUserInput {
  const FirstUserInput({required this.name, this.position, this.password});

  final String name;
  final String? position;
  final String? password;

  JsonMap toJson() => {
    'name': name,
    if (position != null && position!.isNotEmpty) 'position': position,
    if (password != null && password!.isNotEmpty) 'password': password,
  };
}

/// `infobase.create` answer: the id and, with a first user, the session.
class CreatedBase {
  const CreatedBase({required this.id, this.session, this.seeding});

  final String id;
  final AuthSession? session;

  /// For a demo database with volume: continue it with [BasesApi.demoExtend]
  /// until it is complete.
  final BaseSeeding? seeding;
}

/// The `infobase.reset` response: the backup made first and, after a reset to a
/// demo database with volume, how far it is seeded (the setup only).
class ResetResult {
  const ResetResult({this.backup, this.seeding});

  final String? backup;
  final BaseSeeding? seeding;
}

/// Server-level methods of the database registry (`infobase.*`). They work
/// outside the transaction of a database; older servers (and `ledgerd serve`)
/// answer «Method not found».
class BasesApi {
  const BasesApi(this.rpc);

  final Rpc rpc;

  static bool _missing(RpcException e) => e.code == RpcErrorCode.methodNotFound;

  /// `infobase.listAll`: every database, for the program administrator, on a
  /// server that lists none before the login ([AuthStatus.loginByName]).
  Future<BaseRegistry> listAll(String serverPassword) async =>
      BaseRegistry.fromJson(
        asJsonMap(
          await rpc.call('infobase.listAll', {
            'serverPassword': serverPassword,
          }),
          'infobase.listAll',
        ),
      );

  /// The registry, or `null` when the server has none (development mode).
  Future<BaseRegistry?> list() async {
    try {
      return BaseRegistry.fromJson(
        asJsonMap(await rpc.call('infobase.list'), 'infobase.list'),
      );
    } on RpcException catch (e) {
      if (_missing(e)) return null;
      rethrow;
    }
  }

  Future<String> create({
    required String name,
    required String template,
    int? year,
  }) async => (await createBase(name: name, template: template, year: year)).id;

  /// `infobase.create`; with [firstUser] the server creates the user and a
  /// session for them right away.
  ///
  /// [volume] `FULL` makes a demo database with several years: [demoExtend]
  /// continues the response's `seeding` (no year is given then).
  Future<CreatedBase> createBase({
    required String name,
    required String template,
    int? year,
    DemoVolume? volume,
    FirstUserInput? firstUser,
    String? serverPassword,
  }) async {
    final withVolume = volume != null && volume != DemoVolume.off;
    final r = asJsonMap(
      await rpc.call('infobase.create', {
        'name': name,
        'template': template,
        if (!withVolume) 'year': ?year,
        if (withVolume) 'volume': volume.wire,
        if (firstUser != null) 'firstUser': firstUser.toJson(),
        'serverPassword': ?serverPassword,
      }),
    );
    final reader = JsonReader(r);
    final id = reader.requireString('id');
    final token = reader.optString('token');
    final session = reader.optMap('session');
    final seeding = reader.optMap('seeding');
    return CreatedBase(
      id: id,
      session: token == null || session == null
          ? null
          : AuthSession.fromJson({'token': token, 'session': session}),
      seeding: seeding == null ? null : BaseSeeding.fromJson(seeding),
    );
  }

  /// `infobase.demo.extend` fills the demo database [id] with volume. This is a
  /// long server operation whose steps run on the server, each in its own
  /// transaction. A call starts it, or joins the one already running, and
  /// reports how far it got within about 10 s. [stop] is «Зупинити»: the
  /// operation is cancelled and the days already done stay in the database.
  Future<BaseSeeding> demoExtend(String id, {bool stop = false}) async {
    final r = asJsonMap(
      await rpc.call('infobase.demo.extend', {
        'id': id,
        if (stop) 'stop': true,
      }),
      'infobase.demo.extend',
    );
    return BaseSeeding.fromJson(
      asJsonMap(r['seeding'], 'infobase.demo.extend.seeding'),
    );
  }

  Future<void> rename(String id, String name) =>
      rpc.call('infobase.rename', {'id': id, 'name': name});

  Future<String> copy(String id, String name) async => JsonReader(
    asJsonMap(await rpc.call('infobase.copy', {'id': id, 'name': name})),
  ).requireString('id');

  /// Resets database [id] after the name confirmation; the response names the
  /// backup made before the reset. With [volume] `FULL` the database becomes
  /// the setup of a demo database with volume (no [year]) and the response has
  /// its `seeding`: continue it with [demoExtend], as after [createBase].
  Future<ResetResult> reset({
    required String id,
    required String confirm,
    required bool toTemplate,
    String? template,
    int? year,
    DemoVolume? volume,
    bool force = false,
    String? serverPassword,
  }) async {
    final withVolume = toTemplate && volume != null && volume != DemoVolume.off;
    final r = await rpc.call('infobase.reset', {
      'id': id,
      'confirm': confirm,
      if (force) 'force': true,
      'serverPassword': ?serverPassword,
      'mode': toTemplate ? 'template' : 'empty',
      if (toTemplate) 'template': ?template,
      if (toTemplate && !withVolume) 'year': ?year,
      if (withVolume) 'volume': volume.wire,
    });
    if (r is! Map) return const ResetResult();
    final m = asJsonMap(r);
    final seeding = m['seeding'];
    return ResetResult(
      backup: JsonReader(m).optString('backup'),
      seeding: seeding == null
          ? null
          : BaseSeeding.fromJson(asJsonMap(seeding, 'infobase.reset.seeding')),
    );
  }

  /// [force] ends the sessions of the database's other users, as for [reset]
  /// and [restore]. [serverPassword] is for a database the client has no
  /// session in (an older format, a damaged file, a database nobody can sign in
  /// to): the server administrator deletes it.
  Future<String?> delete(
    String id,
    String confirm, {
    bool force = false,
    String? serverPassword,
  }) async {
    final r = await rpc.call('infobase.delete', {
      'id': id,
      'confirm': confirm,
      if (force) 'force': true,
      'serverPassword': ?serverPassword,
    });
    return r is Map ? JsonReader(asJsonMap(r)).optString('trashPath') : null;
  }

  Future<BaseBackups> backups(String id) async {
    final r = await rpc.call('infobase.backup.list', {'id': id});
    final map = r is Map ? asJsonMap(r) : null;
    final offsite = map == null ? null : JsonReader(map).optMap('offsite');
    return BaseBackups(
      files: [
        for (final b in asJsonList(map == null ? r : map['backups']))
          BackupInfo.fromJson(b),
      ],
      offsite: offsite == null ? null : BaseOffsite.fromJson(offsite),
    );
  }

  Future<String?> backup(String id) async {
    final r = await rpc.call('infobase.backup.create', {'id': id});
    if (r is! Map) return null;
    final j = JsonReader(asJsonMap(r));
    return j.optString('file') ?? j.optString('backup');
  }

  Future<void> restore(
    String id,
    String backup,
    String confirm, {
    bool force = false,
  }) => rpc.call('infobase.restore', {
    'id': id,
    'backup': backup,
    'confirm': confirm,
    if (force) 'force': true,
  });

  Future<void> reveal(String id) => rpc.call('infobase.reveal', {'id': id});

  /// `infobase.template.list`; the built-in list with an older server.
  Future<List<DemoTemplate>> demoTemplates(int currentYear) async {
    try {
      return [
        for (final t in asJsonList(await rpc.call('infobase.template.list')))
          DemoTemplate.fromJson(asJsonMap(t)),
      ];
    } on RpcException catch (e) {
      if (_missing(e)) return fallbackDemoTemplates(currentYear);
      rethrow;
    }
  }

  /// Fills the open (empty) database with a demo year (`demo.seed`).
  Future<void> demoSeed({required String template, required int year}) =>
      rpc.call('demo.seed', {
        'year': year,
        if (template != 'demo_trade') 'template': template,
      });
}

final basesApiProvider = Provider<BasesApi>(
  (ref) => BasesApi(ref.watch(rpcProvider)),
);

/// The database registry; `null` in development mode (`ledgerd serve`). A server
/// that lists no databases before the login ([AuthStatus.loginByName]) shows
/// them there only to the program administrator: `null` until their password is
/// entered ([serverAdminProvider]).
///
/// Waits for `auth.status.get`: until then the calls carry no session, and such
/// a server refuses the list even to a signed-in person.
final basesRegistryProvider = FutureProvider<BaseRegistry?>((ref) async {
  final api = ref.watch(basesApiProvider);
  if (ref.watch(authProvider.select((a) => a.phase == AuthPhase.checking))) {
    // The provider runs again as soon as the answer is there.
    return Completer<BaseRegistry?>().future;
  }
  final hidden = ref.watch(
    authProvider.select(
      (a) => a.phase == AuthPhase.signedOut && (a.status?.loginByName ?? false),
    ),
  );
  if (!hidden) return api.list();
  final password = ref.watch(serverAdminProvider);
  return password == null ? null : api.listAll(password);
});

final demoTemplatesProvider = FutureProvider<List<DemoTemplate>>((ref) async {
  final info = await ref.watch(systemInfoProvider.future);
  return ref.watch(basesApiProvider).demoTemplates(info.todayYear);
});

/// The database this client works in: its session's database, otherwise the one
/// it is about to sign in to or last remembers on this server. The server keeps
/// no current database.
final clientBaseIdProvider = Provider<String?>((ref) {
  final auth = ref.watch(authProvider);
  final session = auth.session?.base.id;
  if (session != null && session.isNotEmpty) return session;
  if (auth.baseId != null) return auth.baseId;
  // The remembered database is keyed by the server address.
  ref.watch(serverUrlProvider);
  return ref.read(authProvider.notifier).lastBase;
});

/// The registry entry for [clientBaseIdProvider]; `null` without a registry
/// (`ledgerd serve`) or before the client has chosen a database.
final currentBaseProvider = Provider<BaseInfo?>(
  (ref) => ref
      .watch(basesRegistryProvider)
      .value
      ?.byId(ref.watch(clientBaseIdProvider)),
);

/// The open database's name for the top bar: from the registry, the session,
/// `system.info.get` or, in development mode, the file name. The registry comes
/// first, because «Перейменувати…» in «Ця база» reloads it, while the session
/// keeps the name it had at login.
final currentBaseNameProvider = Provider<String?>((ref) {
  final name = ref.watch(currentBaseProvider)?.name;
  if (name != null) return name;
  // This client's session holds its database; others may work in other
  // databases.
  final session = ref.watch(authProvider).session;
  if (session != null && session.base.name.isNotEmpty) {
    return session.base.name;
  }
  final info = ref.watch(systemInfoProvider).value;
  if (info == null) return null;
  return info.baseName ?? (info.dbFileName.isEmpty ? null : info.dbFileName);
});

/// Confirms by the database name: case-insensitive, leading and trailing spaces
/// ignored.
bool confirmMatchesName(String input, String name) =>
    input.trim().toLowerCase() == name.trim().toLowerCase();

/// `1006 {kind: "NO_BASE"}`: the server has no open database (app mode before
/// the first database is created, or after the current one is deleted).
bool isNoBaseError(Object? error) {
  if (error is! RpcException || error.code != RpcErrorCode.businessRule) {
    return false;
  }
  final data = error.data;
  return data is Map && data['kind'] == 'NO_BASE';
}
