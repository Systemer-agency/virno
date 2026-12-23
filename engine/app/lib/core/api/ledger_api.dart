import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart' show visibleForTesting;

import '../json.dart';
import '../models/models.dart';
import '../rpc/rpc_client.dart';
import 'artifacts.dart';

/// Typed facade over the JSON-RPC methods used by the generic UIs. Feature
/// modules may call [rpc] directly for their own methods.
class LedgerApi {
  const LedgerApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, [JsonMap? params]) async =>
      asJsonMap(await RpcAhead.call(rpc, method, params), method);

  Future<List<JsonMap>> _list(String method, [JsonMap? params]) async => [
    for (final e in asJsonList(
      await RpcAhead.call(rpc, method, params),
      method,
    ))
      asJsonMap(e, method),
  ];

  /// Starts, together with `doc.get`, the other calls that the form of the
  /// saved document [id] makes for every document: its print forms, «Ввести на
  /// підставі» and its files. Each needs only the id, so not waiting for
  /// `doc.get` saves a round trip (≈ 0,13 s on a network server). Their panels
  /// take the answers when they ask ([RpcAhead]). The postings (of a posted
  /// document only) and the related documents (on their tab only) depend on
  /// what `doc.get` answers, so they are requested after it.
  void formCompanionsAhead(String id) {
    for (final (method, params) in formCompanions(id)) {
      RpcAhead.start(rpc, method, params);
    }
  }

  /// The calls of [formCompanionsAhead], with the params their panels send.
  static List<(String, JsonMap)> formCompanions(String id) => [
    ('print.form.list', {'document': id}),
    ('attachment.list', {'owner': id}),
    ('doc.basedOnOption.list', {'id': id}),
  ];

  // --- system & metadata -------------------------------------------------

  Future<SystemInfo> systemInfo() async =>
      SystemInfo.fromJson(await _map('system.info.get'));

  /// `meta.model`: the whole model of the build in one call (document and
  /// catalog types, reports, registers, subconto kinds, closing steps, policy
  /// options), served as an artifact: given the [etag] of the kept copy, the
  /// server answers `notModified` if nothing changed. It is the client's only
  /// source of the build's metadata (`metaModelProvider`).
  Future<ArtifactAnswer> metaModel({String? etag}) =>
      readArtifact(rpc, 'meta.model', etag: etag);

  /// Chart of accounts. With [choice] (an `account` field of a form), or
  /// the direct [prefixes] / [leafOnly], the server returns the matching
  /// accounts and their parents with `selectable: false`.
  Future<List<AccountMeta>> accounts({
    String? search,
    ChoiceRequest? choice,
    List<String>? prefixes,
    bool leafOnly = false,
  }) async => [
    for (final j in await _list('meta.accounts', {
      if (search != null && search.isNotEmpty) 'search': search,
      if (choice != null) 'choice': choiceRequestToJson(choice),
      if (prefixes != null && prefixes.isNotEmpty) 'prefixes': prefixes,
      if (leafOnly) 'leafOnly': true,
    }))
      AccountMeta.fromJson(j),
  ];

  // --- catalogs -----------------------------------------------------------

  /// `catalog.list`. [choice] asks the server to apply the choice parameters of
  /// that form field (the answer lists the chips in `applied`); [choiceAll]
  /// lifts the soft ones. [dataIn] filters directly by data fields
  /// (`{field: [values]}`); [subtype] selects the items of one type of a
  /// subtyped catalog (the objects of «Проєкт»). [orderBy] is `code`, `name` or
  /// a data field; groups always come first.
  Future<ChoicePaged<CatalogItem>> catalogList({
    required String type,
    String? org,
    String? search,
    String? parent,
    bool includeDeleted = false,
    bool groupsOnly = false,
    int limit = 100,
    int offset = 0,
    ChoiceRequest? choice,
    bool choiceAll = false,
    Map<String, List<Object?>>? dataIn,
    String? orderBy,
    bool ascending = true,
    String? around,
    String? subtype,
  }) async {
    final r = JsonReader(
      await _map('catalog.list', {
        'type': type,
        'subtype': ?subtype,
        'org': ?org,
        if (search != null && search.isNotEmpty) 'search': search,
        'parent': ?parent,
        if (includeDeleted) 'includeDeleted': true,
        if (groupsOnly) 'groupsOnly': true,
        'limit': limit,
        if (choice != null) 'choice': choiceRequestToJson(choice),
        if (choice != null && choiceAll) 'choiceAll': true,
        if (dataIn != null && dataIn.isNotEmpty) 'dataIn': dataIn,
        if (orderBy != null) ...{'orderBy': orderBy, 'ascending': ascending},
        // The page that holds this item (a picker opens on the field's value);
        // `offset` would take precedence over it.
        if (around != null && offset == 0)
          'around': around
        else
          'offset': offset,
      }),
    );
    final items = [for (final j in r.mapList('items')) CatalogItem.fromJson(j)];
    return ChoicePaged(
      items: items,
      total: r.intOr('total', items.length),
      applied: ChoiceApplied.listFrom(r['applied']),
      relaxed: r.boolOr('relaxed', false),
      actions: AvailableActions.fromJson(r['availableActions']),
    );
  }

  /// `analytics.field.list`: the fields of the block «Аналітика» of [org] on
  /// [date], that is, the types of analytics its rules switch on then. With
  /// [docType], fields come only for a type of document that has a block (none
  /// for the others).
  Future<List<AnalyticsField>> analyticsFields(
    String org,
    String date, {
    String? docType,
  }) async {
    final r = JsonReader(
      await _map('analytics.field.list', {
        'org': org,
        'date': date,
        'docType': ?docType,
      }),
    );
    return [for (final f in r.mapList('fields')) AnalyticsField.fromJson(f)];
  }

  Future<CatalogItem> catalogGet(String type, String id) async =>
      CatalogItem.fromJson(await _map('catalog.get', {'type': type, 'id': id}));

  /// `catalog.new`: the template of a new item created from a picker. It is
  /// filled with the defaults, the organization and the strict choice
  /// conditions of [choice]: one value fills the field, while several values of
  /// an enum narrow its options ([CatalogItem.fieldStates]) and fill in the
  /// first. [name] is the text typed in the picker's search. Nothing is saved.
  /// As in `catalog.get`, the display texts of the filled references come in
  /// `data` as `<field>\$`.
  Future<CatalogItem> catalogNew(
    String type, {
    String? org,
    ChoiceRequest? choice,
    String? name,
    String? parent,
    bool isGroup = false,
    String? subtype,
  }) async {
    final r = JsonReader(
      await _map('catalog.new', {
        'type': type,
        'subtype': ?subtype,
        'org': ?org,
        if (choice != null) 'choice': choiceRequestToJson(choice),
        if (name != null && name.trim().isNotEmpty) 'name': name.trim(),
        'parent': ?parent,
        if (isGroup) 'isGroup': true,
      }),
    );
    final item = CatalogItem.fromJson({
      ...r.mapOr('item'),
      'fieldStates': r['fieldStates'],
    });
    for (final e in r.mapOr('repr').entries) {
      item.data['${e.key}\$'] = e.value;
    }
    return item;
  }

  /// `catalog.save`. The item carries the version it was read with
  /// ([CatalogItem.version], or [version] if given): the server answers 1005 if
  /// somebody has saved it since.
  Future<CatalogItem> catalogSave(
    String type,
    CatalogItem item, {
    int? version,
  }) async => CatalogItem.fromJson(
    await _map('catalog.save', {
      'type': type,
      'item': {
        ...item.toJson(),
        if (item.id != null && version != null && version > 0)
          'version': version,
      },
    }),
  );

  Future<CatalogItem> catalogMarkDeleted(
    String type,
    String id,
    bool mark,
  ) async => CatalogItem.fromJson(
    await _map('catalog.markDeleted', {'type': type, 'id': id, 'mark': mark}),
  );

  // --- documents ----------------------------------------------------------

  /// `doc.list`. [choice] / [choiceAll] work as in [catalogList]; [where]
  /// filters by the search keys of the types (`{field: KeyCond}`, for a field
  /// the metadata marks `key: true`; a row key is `<table>.<field>`). [orderBy]
  /// is a journal column key (`date`, `number`, `type`, `counterparty`,
  /// `total`, `status`, `comment`, `author`), sent as the `DocOrderBy` wire
  /// value (`DATE`, `NUMBER`…); [ascending] `null` keeps the server's default
  /// order.
  ///
  /// [counterparty] finds the documents where it is the party of the deal
  /// (`settles`). [party] finds every document where the counterparty or the
  /// employee is a party in any field of the header or the rows, in any role
  /// (or only in [partyRole]), each row with its `partyRole`, `partyRole$`,
  /// `partyField`. An older server answers [party] with 1001 on the param
  /// `party`. [includeDeleted] `false` leaves out the documents marked for
  /// deletion (by default the server keeps them). [ids] (at most 100) limits
  /// the result to these documents, in journal order; the other filters still
  /// apply, and a document of another organization or one the caller may not
  /// read is not returned. [after] is the cursor of the previous page (`next`):
  /// it gives the page after it in the order by moment, instead of [offset].
  Future<ChoicePaged<DocListItem>> docList({
    String? org,
    List<String>? ids,
    List<String>? types,
    String? from,
    String? to,
    DocStatus? status,
    String? search,
    String? counterparty,
    String? party,
    String? partyRole,
    int limit = 100,
    int offset = 0,
    ChoiceRequest? choice,
    bool choiceAll = false,
    Map<String, KeyCond>? where,
    String? orderBy,
    bool? ascending,
    bool? includeDeleted,
    String? after,
  }) async {
    final r = JsonReader(
      await _map('doc.list', {
        'org': ?org,
        'ids': ?ids,
        if (types != null && types.isNotEmpty) 'types': types,
        'from': ?from,
        'to': ?to,
        if (status != null) 'status': status.wire,
        if (search != null && search.isNotEmpty) 'search': search,
        'counterparty': ?counterparty,
        'party': ?party,
        'partyRole': ?partyRole,
        'limit': limit,
        if (after != null) 'after': after else 'offset': offset,
        if (choice != null) 'choice': choiceRequestToJson(choice),
        if (choice != null && choiceAll) 'choiceAll': true,
        if (where != null && where.isNotEmpty)
          'where': {for (final e in where.entries) e.key: e.value.toJson()},
        'orderBy': ?(orderBy == null ? null : upperSnake(orderBy)),
        'ascending': ?ascending,
        'includeDeleted': ?includeDeleted,
      }),
    );
    final items = [for (final j in r.mapList('items')) DocListItem.fromJson(j)];
    return ChoicePaged(
      items: items,
      total: r.intOr('total', items.length),
      applied: ChoiceApplied.listFrom(r['applied']),
      relaxed: r.boolOr('relaxed', false),
      actions: AvailableActions.fromJson(r['availableActions']),
      next: r['next'] as String?,
    );
  }

  Future<Document> _doc(String method, JsonMap params) async {
    // A document is about to change: answers requested ahead must not be read
    // after it.
    if (!_docReads.contains(method)) RpcAhead.forget(rpc);
    return Document.fromJson(await _map(method, params));
  }

  /// The methods of [_doc] that change nothing.
  static const _docReads = {
    'doc.get',
    'doc.new',
    'doc.recalculate',
    'doc.copy',
    'doc.version.get',
  };

  Future<Document> docGet(String id) => _doc('doc.get', {'id': id});

  Future<Document> docNew(
    String type,
    String org, {
    String? basedOn,
    String? date,
  }) => _doc('doc.new', {
    'type': type,
    'org': org,
    'basedOn': ?basedOn,
    'date': ?date,
  });

  /// `doc.recalculate`. [changed] are the paths the user changed since the last
  /// applied answer (`counterparty`, `goods[2].item`): the server clears and
  /// fills the dependent fields and reports it in `choiceNotices`.
  Future<Document> docRecalc(Document doc, {List<String> changed = const []}) =>
      _doc('doc.recalculate', {
        'doc': doc.toJson(),
        if (changed.isNotEmpty) 'changed': changed,
      });

  /// Runs a module form command ([formCommand]). It returns either the changed,
  /// unsaved document or, for a command that writes, the header field values it
  /// gave (only what it wrote: `retail.salesReport.reserveCashOrderNumber` →
  /// `{cashOrderNumber}`).
  Future<FormCommandAnswer> formCommand(
    String method,
    Document doc, {
    Map<String, Object?> params = const {},
  }) async {
    RpcAhead.forget(rpc);
    final answer = await _map(method, {...params, 'doc': doc.toJson()});
    return answer.containsKey('header')
        ? FormCommandDocument(Document.fromJson(answer))
        : FormCommandValues(answer);
  }

  /// Runs a module form command (`DocumentTypeMeta.commands`): sends `{doc}`
  /// and the [params] the command asked for (`CommandMeta.params`) and returns
  /// the changed, unsaved document.
  Future<Document> docCommand(
    String method,
    Document doc, {
    Map<String, Object?> params = const {},
  }) => _doc(method, {...params, 'doc': doc.toJson()});

  Future<Document> docSave(Document doc, {bool post = false}) =>
      _doc('doc.save', {'doc': doc.toJson(), 'post': post});

  Future<Document> docPost(String id) => _doc('doc.post', {'id': id});

  Future<Document> docUnpost(String id) => _doc('doc.unpost', {'id': id});

  /// `doc.number.set` («Змінити номер»): gives the stored document [id], at
  /// version [expectedVersion], the internal number [number]; a posted one is
  /// reposted. Returns the saved document.
  Future<Document> docNumberSet(
    String id,
    String number, {
    required int expectedVersion,
  }) => _doc('doc.number.set', {
    'id': id,
    'number': number,
    'expectedVersion': expectedVersion,
  });

  Future<Document> docMarkDeleted(String id, bool mark) =>
      _doc('doc.markDeleted', {'id': id, 'mark': mark});

  /// `doc.copy`: an unsaved copy dated [date]; without it, the date is set as
  /// by `doc.new`.
  Future<Document> docCopy(String id, {String? date}) =>
      _doc('doc.copy', {'id': id, 'date': ?date});

  /// «Ввести на підставі» entries for the saved document [id]: available
  /// ones first, then the unavailable ones with the reason.
  Future<List<BasedOnOption>> docBasedOnOptions(String id) async => [
    for (final j in await _list('doc.basedOnOption.list', {'id': id}))
      BasedOnOption.fromJson(j),
  ];

  /// `choice.links.calculate`: the server clears and fills the fields that
  /// depend on [changed] (catalog item forms, report params).
  /// [ChoiceRequest.field] is not sent. [previous] holds the values of the
  /// changed fields before the change, so that a field still filled from the
  /// previously chosen object follows the new one. [id] is the stored catalog
  /// item whose card is edited (the answer includes the read-only fields its
  /// save computes).
  Future<ChoiceLinks> choiceLinks(
    ChoiceRequest req,
    List<String> changed, {
    JsonMap previous = const {},
    String? id,
  }) async => ChoiceLinks.fromJson(
    await _map('choice.links.calculate', {
      ...choiceRequestToJson(req, withField: false),
      'changed': changed,
      if (previous.isNotEmpty) 'previous': previous,
      'id': ?id,
    }),
  );

  Future<DocMovements> docMovements(String id) async =>
      DocMovements.fromJson(await _map('doc.movements.get', {'id': id}));

  /// «Пов'язані документи» of [id]: the trees rooted at its highest documents,
  /// following every kind of link.
  Future<RelatedForest> docRelated(String id) async =>
      RelatedForest.fromJson(await _map('links.get', {'id': id}));

  /// The next documents of [group] under the document [node] of the
  /// «Пов'язані документи» of [id], after the first [offset] ones
  /// («ще N…»).
  Future<RelatedPage> docRelatedExpand(
    String id, {
    required String node,
    required RelatedGroup group,
    required int offset,
  }) async => RelatedPage.fromJson(
    await _map('links.group.list', {
      'id': id,
      'node': node,
      ...group.toJson(),
      'offset': offset,
    }),
  );

  Future<List<DocVersion>> docVersions(String id) async => [
    for (final j in await _list('doc.version.list', {'id': id}))
      DocVersion.fromJson(j),
  ];

  Future<Document> docVersion(String id, int version) =>
      _doc('doc.version.get', {'id': id, 'version': version});

  // --- reports ------------------------------------------------------------

  Future<ReportResult> reportRun(String code, JsonMap params) async =>
      ReportResult.fromJson(
        await _map('report.run', {'code': code, 'params': params}),
      );

  // --- print forms ----------------------------------------------------------

  /// Print forms of a saved document ([docId]) or of a report ([report]).
  Future<List<PrintFormMeta>> printForms({
    String? docId,
    String? report,
  }) async {
    assert(docId != null || report != null, 'docId or report is required');
    return [
      for (final j in await _list('print.form.list', {
        'document': ?docId,
        'report': ?report,
      }))
        PrintFormMeta.fromJson(j),
    ];
  }

  /// Renders a saved document as PDF; without [form] the default form of
  /// its type is used, without [language] the default language of the form.
  Future<PrintedFile> printDocument(
    String docId, {
    String? form,
    String? language,
  }) async => PrintedFile.fromJson(
    await _map('print.document', {
      'id': docId,
      'form': ?form,
      'language': ?language,
    }),
  );

  /// Runs report [code] with [params] and renders it as PDF.
  Future<PrintedFile> printReport(
    String code,
    JsonMap params, {
    String? form,
    String? language,
  }) async => PrintedFile.fromJson(
    await _map('print.report', {
      'code': code,
      'params': params,
      'form': ?form,
      'language': ?language,
    }),
  );
}

/// Calls started before the code that needs their answers: [start] sends a read
/// now, and the first [call] of the same method with the same params takes its
/// answer instead of sending it again. This is not a cache: each answer is
/// taken once, and one not taken within [keep] is dropped (there is no timer:
/// its age is checked when the next call comes). [forget] drops them all when
/// the user changes something (a saved document), so a later call never gets an
/// answer older than a change.
abstract final class RpcAhead {
  /// How long an answer started ahead waits for its call.
  static const keep = Duration(seconds: 5);

  /// The clock used for [keep] (a test moves it).
  @visibleForTesting
  static DateTime Function() now = DateTime.now;

  static final _byRpc = Expando<Map<String, (DateTime, Future<Object?>)>>(
    'rpcAhead',
  );

  static String _key(String method, JsonMap? params) =>
      '$method ${jsonEncode(params ?? const {})}';

  /// Sends [method] with [params] now; the answer waits for its [call].
  static void start(Rpc rpc, String method, JsonMap params) {
    final ahead = _byRpc[rpc] ??= {};
    final at = now();
    ahead.removeWhere((_, v) => at.difference(v.$1) > keep);
    final key = _key(method, params);
    if (ahead.containsKey(key)) return;
    final answer = rpc.call(method, params);
    // A failure that nobody takes must not become an unhandled error.
    unawaited(answer.then<void>((_) {}, onError: (Object _) {}));
    ahead[key] = (at, answer);
  }

  /// Returns the answer of [method] with [params]: the one started ahead within
  /// [keep], if any (it is taken only once), otherwise that of a new call.
  static Future<Object?> call(Rpc rpc, String method, [JsonMap? params]) {
    final ahead = _byRpc[rpc]?.remove(_key(method, params));
    if (ahead != null && now().difference(ahead.$1) <= keep) return ahead.$2;
    return rpc.call(method, params);
  }

  /// Drops every answer started ahead on [rpc] (something changed).
  static void forget(Rpc rpc) => _byRpc[rpc]?.clear();
}

/// The answer of a module form command ([LedgerApi.formCommand]).
sealed class FormCommandAnswer {
  const FormCommandAnswer();
}

/// The document the command built, unsaved: it replaces the edited one.
final class FormCommandDocument extends FormCommandAnswer {
  const FormCommandDocument(this.doc);

  final Document doc;
}

/// Header field values returned by a command that writes (a reserved number):
/// the form fills them in as if typed (`null` means nothing was given).
final class FormCommandValues extends FormCommandAnswer {
  const FormCommandValues(this.header);

  final JsonMap header;
}
