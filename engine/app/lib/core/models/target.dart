import 'dart:convert';

import '../json.dart';
import 'server_enums.g.dart';

// The [Target] kinds the client knows ([TargetKind], the `kind` of the API's
// shared schema `Target`) are generated. [Target.parse] turns each into its
// class with an exhaustive switch, and the shell opens each class with another
// one (`targetPlace`, `shell/target_place.dart`), so a kind without a class or
// a screen does not compile.
export 'server_enums.g.dart' show TargetKind;

/// Why a value is not a target the client can open; [message] explains it to
/// the user in Ukrainian. [unknownKind] means the value names a kind of screen
/// this version of the program does not know (a newer server).
class TargetError implements Exception {
  const TargetError(this.message, {this.unknownKind = false});

  final String message;
  final bool unknownKind;

  @override
  String toString() => message;
}

/// The maximum length of a link's `t` that the client reads. The server issues
/// links of at most 2 000 characters (`ui.target.resolve`), so a longer one did
/// not come from it.
const maxTargetParamLength = 4096;

/// A program screen as data: the API's shared schema `Target`
/// (`ui.target.resolve`, the `target` of `api.search` results, the link
/// `<адреса сервера>/#/open?t=<ціль>`). An agent names the screen, and the
/// client knows which route it is (`shell/target_place.dart`).
///
/// Sealed: every switch over the kinds is exhaustive.
sealed class Target {
  const Target();

  TargetKind get kind;

  /// The fields of the target after `kind`, in the order of the type; the
  /// empty ones are left out (as the server writes them).
  JsonMap get _fields;

  JsonMap toJson() => {'kind': kind.wire, ..._fields};

  /// The `t` of a `/open?t=…` link: the target's JSON in UTF-8, encoded as
  /// base64url (RFC 4648 §5) without `=`, as the server builds it.
  String toParam() =>
      base64Url.encode(utf8.encode(jsonEncode(toJson()))).replaceAll('=', '');

  /// The target in a link's `t` ([toParam]; with or without `=`).
  static Target fromParam(String t) {
    final text = t.trim();
    if (text.isEmpty) {
      throw const TargetError('Посилання не містить екрана, який відкрити');
    }
    if (text.length > maxTargetParamLength) {
      throw const TargetError(
        'Посилання задовге: такого програма не дає. Попросіть посилання ще раз',
      );
    }
    final Object? json;
    try {
      json = jsonDecode(
        utf8.decode(base64Url.decode(base64Url.normalize(text))),
      );
    } on FormatException {
      throw const TargetError(
        'Посилання пошкоджене: його не вдалося прочитати. Можливо, його '
        'скопійовано не повністю',
      );
    }
    return parse(json);
  }

  /// The target of [json] (an object of the schema `Target`). An unknown kind,
  /// a missing field, a field of the wrong type or a field the kind does not
  /// have is a [TargetError]; the server checks the value formats
  /// (`ui.target.resolve`).
  static Target parse(Object? json) {
    if (json is! Map) {
      throw const TargetError('Посилання пошкоджене: у ньому немає екрана');
    }
    final map = asJsonMap(json);
    final wire = map['kind'];
    if (wire is! String || wire.isEmpty) {
      throw const TargetError('Посилання пошкоджене: не сказано, який екран');
    }
    final kind = TargetKind.parse(wire);
    if (kind == null) {
      throw const TargetError(
        'Цей екран у цій версії програми не відкривається. Можливо, '
        'програму варто оновити',
        unknownKind: true,
      );
    }
    final f = _Fields(map);
    final target = switch (kind) {
      TargetKind.dashboard => const DashboardTarget(),
      TargetKind.documentJournal => DocumentJournalTarget(
        type: f.optString('type'),
        section: f.optString('section'),
        status: f.optString('status'),
        from: f.optString('from'),
        to: f.optString('to'),
        postable: f.optBool('postable'),
        includeDeleted: f.optBool('includeDeleted'),
      ),
      TargetKind.document => DocumentTarget(f.string('id')),
      TargetKind.newDocument => NewDocumentTarget(
        f.string('type'),
        basedOn: f.optString('basedOn'),
      ),
      TargetKind.catalog => CatalogTarget(f.string('type')),
      TargetKind.catalogItem => CatalogItemTarget(
        f.string('type'),
        f.string('id'),
      ),
      TargetKind.newCatalogItem => NewCatalogItemTarget(
        f.string('type'),
        parent: f.optString('parent'),
        group: f.optBool('group') ?? false,
        copyOf: f.optString('copyOf'),
      ),
      TargetKind.report => ReportTarget(
        f.string('code'),
        params: f.scalars('params'),
        run: f.optBool('run') ?? false,
      ),
      TargetKind.section => SectionTarget(f.string('code')),
      TargetKind.processor => ProcessorTarget(
        f.string('code'),
        period: f.optString('period'),
      ),
      TargetKind.regform => RegformTarget(
        f.string('form'),
        period: f.optString('period'),
        state: f.optString('state'),
        document: f.optString('document'),
      ),
      TargetKind.closing => ClosingTarget(
        period: f.optString('period'),
        year: f.optInt('year'),
      ),
      TargetKind.chartOfAccounts => const ChartOfAccountsTarget(),
      TargetKind.settings => SettingsTarget(
        f.string('tab'),
        option: f.optString('option'),
        currency: f.optString('currency'),
        norm: f.optString('norm'),
        date: f.optString('date'),
        setting: f.optString('setting'),
      ),
      TargetKind.helpPage => HelpPageTarget(
        f.string('page'),
        anchor: f.optString('anchor'),
      ),
      TargetKind.auditJournal => AuditJournalTarget(
        user: f.optString('user'),
        entity: f.optString('entity'),
        entityId: f.optString('entityId'),
      ),
    };
    f.checkNoOthers();
    return target;
  }

  @override
  bool operator ==(Object other) =>
      other is Target && jsonEncode(toJson()) == jsonEncode(other.toJson());

  @override
  int get hashCode => jsonEncode(toJson()).hashCode;

  @override
  String toString() => jsonEncode(toJson());
}

/// Reads the fields of a target and remembers which ones it read, so that a
/// field the kind does not have is an error ([checkNoOthers]), as in the schema
/// (`additionalProperties: false`).
class _Fields {
  _Fields(this._map);

  final JsonMap _map;
  final _read = <String>{'kind'};

  Never _wrong(String name, String what) =>
      throw TargetError('Посилання пошкоджене: поле «$name» має бути $what');

  Object? _take(String name) {
    _read.add(name);
    return _map[name];
  }

  String string(String name) {
    final v = _take(name);
    if (v is String && v.isNotEmpty) return v;
    if (v == null) {
      throw TargetError('Посилання пошкоджене: бракує поля «$name»');
    }
    _wrong(name, 'рядком');
  }

  String? optString(String name) {
    final v = _take(name);
    if (v == null) return null;
    if (v is String) return v.isEmpty ? null : v;
    _wrong(name, 'рядком');
  }

  bool? optBool(String name) {
    final v = _take(name);
    if (v == null || v is bool) return v as bool?;
    _wrong(name, 'так або ні');
  }

  int? optInt(String name) {
    final v = _take(name);
    if (v == null) return null;
    if (v is int) return v;
    if (v is double && v == v.truncateToDouble()) return v.toInt();
    _wrong(name, 'цілим числом');
  }

  /// An object of scalars (the parameters of a report).
  JsonMap scalars(String name) {
    final v = _take(name);
    if (v == null) return const {};
    if (v is! Map) _wrong(name, "об'єктом");
    final out = <String, Object?>{};
    for (final MapEntry(:key, :value) in v.entries) {
      if (value is! String && value is! num && value is! bool) {
        _wrong('$name.$key', 'рядком, числом або так/ні');
      }
      out['$key'] = value;
    }
    return out;
  }

  void checkNoOthers() {
    final others = [
      for (final k in _map.keys)
        if (!_read.contains(k)) k,
    ];
    if (others.isNotEmpty) {
      throw TargetError(
        'Посилання пошкоджене: зайві поля ${others.map((k) => '«$k»').join(', ')}',
      );
    }
  }
}

/// «Робочий стіл» (Головна).
final class DashboardTarget extends Target {
  const DashboardTarget();

  @override
  TargetKind get kind => TargetKind.dashboard;

  @override
  JsonMap get _fields => const {};
}

/// The document journal of [type] or of the [section]; with neither, it is
/// «Журнал операцій». [status] (`DRAFT`, `POSTED`), [from] and [to]
/// (`YYYY-MM-DD`), [postable] (`true`: only the types that are posted) and
/// [includeDeleted] (`false`: without the documents marked for deletion) form a
/// one-off filter, as a section's counters give it (`review.signal.list`).
final class DocumentJournalTarget extends Target {
  const DocumentJournalTarget({
    this.type,
    this.section,
    this.status,
    this.from,
    this.to,
    this.postable,
    this.includeDeleted,
  });

  final String? type;
  final String? section;
  final String? status;
  final String? from;
  final String? to;
  final bool? postable;
  final bool? includeDeleted;

  @override
  TargetKind get kind => TargetKind.documentJournal;

  @override
  JsonMap get _fields => {
    'type': ?type,
    'section': ?section,
    'status': ?status,
    'from': ?from,
    'to': ?to,
    'postable': ?postable,
    'includeDeleted': ?includeDeleted,
  };
}

/// A saved document.
final class DocumentTarget extends Target {
  const DocumentTarget(this.id);

  final String id;

  @override
  TargetKind get kind => TargetKind.document;

  @override
  JsonMap get _fields => {'id': id};
}

/// A new document of [type], also «на підставі» the document [basedOn].
final class NewDocumentTarget extends Target {
  const NewDocumentTarget(this.type, {this.basedOn});

  final String type;
  final String? basedOn;

  @override
  TargetKind get kind => TargetKind.newDocument;

  @override
  JsonMap get _fields => {'type': type, 'basedOn': ?basedOn};
}

/// The list of a catalog.
final class CatalogTarget extends Target {
  const CatalogTarget(this.type);

  final String type;

  @override
  TargetKind get kind => TargetKind.catalog;

  @override
  JsonMap get _fields => {'type': type};
}

/// The card of a catalog item.
final class CatalogItemTarget extends Target {
  const CatalogItemTarget(this.type, this.id);

  final String type;
  final String id;

  @override
  TargetKind get kind => TargetKind.catalogItem;

  @override
  JsonMap get _fields => {'type': type, 'id': id};
}

/// The card of a new item of a catalog: in the group [parent], a group
/// itself ([group]), a copy of [copyOf].
final class NewCatalogItemTarget extends Target {
  const NewCatalogItemTarget(
    this.type, {
    this.parent,
    this.group = false,
    this.copyOf,
  });

  final String type;
  final String? parent;
  final bool group;
  final String? copyOf;

  @override
  TargetKind get kind => TargetKind.newCatalogItem;

  @override
  JsonMap get _fields => {
    'type': type,
    'parent': ?parent,
    if (group) 'group': true,
    'copyOf': ?copyOf,
  };
}

/// A report with its [params]; [run] means it is built immediately.
final class ReportTarget extends Target {
  const ReportTarget(this.code, {this.params = const {}, this.run = false});

  final String code;
  final JsonMap params;
  final bool run;

  @override
  TargetKind get kind => TargetKind.report;

  @override
  JsonMap get _fields => {
    'code': code,
    if (params.isNotEmpty) 'params': params,
    if (run) 'run': true,
  };
}

/// A section of the menu (`meta.sections`).
final class SectionTarget extends Target {
  const SectionTarget(this.code);

  final String code;

  @override
  TargetKind get kind => TargetKind.section;

  @override
  JsonMap get _fields => {'code': code};
}

/// A processor of a section (an item `PROCESSOR` of `meta.sections`), on
/// the month [period] (`2026-01`) when its screen is of a month.
final class ProcessorTarget extends Target {
  const ProcessorTarget(this.code, {this.period});

  final String code;
  final String? period;

  @override
  TargetKind get kind => TargetKind.processor;

  @override
  JsonMap get _fields => {'code': code, 'period': ?period};
}

/// «Регламентована звітність»: the package of [form] for [period] in
/// [state] (`ORIGINAL`, `NEW`, `CLARIFYING`), of the document [document]
/// for a form filed by documents.
final class RegformTarget extends Target {
  const RegformTarget(this.form, {this.period, this.state, this.document});

  final String form;
  final String? period;
  final String? state;
  final String? document;

  @override
  TargetKind get kind => TargetKind.regform;

  @override
  JsonMap get _fields => {
    'form': form,
    'period': ?period,
    'state': ?state,
    'document': ?document,
  };
}

/// «Закриття періоду» of the month [period] or the year [year].
final class ClosingTarget extends Target {
  const ClosingTarget({this.period, this.year});

  final String? period;
  final int? year;

  @override
  TargetKind get kind => TargetKind.closing;

  @override
  JsonMap get _fields => {'period': ?period, 'year': ?year};
}

/// «План рахунків».
final class ChartOfAccountsTarget extends Target {
  const ChartOfAccountsTarget();

  @override
  TargetKind get kind => TargetKind.chartOfAccounts;

  @override
  JsonMap get _fields => const {};
}

/// A tab of «Налаштування» ([tab]: `GENERAL`, `ACCOUNTING`, `NORMS`,
/// `PROGRAM`, `RATES`, `INTERFACE`, `NETWORK`, `BUG_REPORTS`) on an option
/// of the policy, a norm on a date, a setting of the program or a currency.
final class SettingsTarget extends Target {
  const SettingsTarget(
    this.tab, {
    this.option,
    this.currency,
    this.norm,
    this.date,
    this.setting,
  });

  final String tab;
  final String? option;
  final String? currency;
  final String? norm;
  final String? date;
  final String? setting;

  @override
  TargetKind get kind => TargetKind.settings;

  @override
  JsonMap get _fields => {
    'tab': tab,
    'option': ?option,
    'currency': ?currency,
    'norm': ?norm,
    'date': ?date,
    'setting': ?setting,
  };
}

/// A page of «Можливості програми» at the heading [anchor].
final class HelpPageTarget extends Target {
  const HelpPageTarget(this.page, {this.anchor});

  final String page;
  final String? anchor;

  @override
  TargetKind get kind => TargetKind.helpPage;

  @override
  JsonMap get _fields => {'page': page, 'anchor': ?anchor};
}

/// «Журнал змін» filtered by a user or an object.
final class AuditJournalTarget extends Target {
  const AuditJournalTarget({this.user, this.entity, this.entityId});

  final String? user;
  final String? entity;
  final String? entityId;

  @override
  TargetKind get kind => TargetKind.auditJournal;

  @override
  JsonMap get _fields => {
    'user': ?user,
    'entity': ?entity,
    'entityId': ?entityId,
  };
}
