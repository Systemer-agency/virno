// Metadata of a live ledgerd parsed by the app's models: every kind, type
// reference and module the server describes must be known to the client.
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/validation/validation_errors.dart';
import 'package:oblik/features/closing/closing_api.dart';

import 'support/key_audit.dart';
import 'support/live_server.dart';

/// Wire names of [FieldKind] (anything else would fall back to text).
final _knownKinds = {for (final k in FieldKind.values) wireName(k)};

/// RPC methods the client (lib/**) calls in every edition; the server must have
/// all of them. A method of one edition that the client offers only when the
/// server has it (`doc.explanation.get`) is not listed here.
const _clientMethods = [
  'system.info.get',
  'system.reset',
  'meta.catalogTypes',
  'meta.documentTypes',
  'meta.reports',
  'meta.accounts',
  'meta.closingSteps',
  'meta.subcontoKinds',
  'catalog.list',
  'catalog.get',
  'catalog.save',
  'catalog.markDeleted',
  'doc.list',
  'doc.get',
  'doc.new',
  'doc.recalculate',
  'doc.save',
  'doc.post',
  'doc.unpost',
  'doc.markDeleted',
  'doc.copy',
  'doc.movements.get',
  'links.get',
  'links.group.list',
  'doc.version.list',
  'doc.version.get',
  'report.run',
  'print.form.list',
  'print.document',
  'print.report',
  'period.lock.get',
  'period.lock.set',
  'norms.list',
  'norms.effective.get',
  'norms.versions.list',
  'norms.versions.set',
  'norms.versions.withdraw',
  'norms.versions.acceptBuiltin',
  'norms.versions.diff',
  'policy.get',
  'policy.set',
  'cash.bankStatement.preview',
  'cash.bankStatement.import',
  'vat.taxInvoice.generate',
  'vat.erpn.submit',
  'vat.erpn.explain',
  'vat.erpnStatus.list',
  'vat.deadline.list',
  'vat.registrationLimit.get',
  'vat.declaration.get',
  'payroll.calculate',
  'payroll.preview',
  'payroll.payslip.get',
  'closing.month.list',
  'closing.month.get',
  'closing.month.preview',
  'closing.month.close',
  'closing.month.reopen',
  'closing.year.close',
  'rpc.discover',
  'meta.sections',
  'meta.model',
  'setup.draft.get',
  'setup.draft.set',
  'org.create',
  'regforms.form.list',
  'regforms.preview',
  'fuel.norm.calculate',
  'regforms.export',
  'regforms.submission.list',
  'regforms.submission.download',
  'regforms.submission.setStatus',
  'regforms.validate',
  'migration.analyze',
  'migration.preview',
  'migration.import',
  'migration.batch.list',
  'migration.template.get',
];

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('system', () {
    test('system.info.get lists every module with a Ukrainian label', () async {
      final info = await server!.api.systemInfo();
      expect(info.version, matches(RegExp(r'^\d+\.\d+\.\d+')));
      expect(DateTime.tryParse(info.today ?? ''), isNotNull);
      // Registration order of ledgerd: print and regforms (crates of the
      // platform) right after the engine, retail after inventory, fop after
      // payroll, fuel after them, everything before closing; the statements
      // right before closing.
      expect(info.modules.map((m) => m.code), [
        'engine',
        'print',
        'regforms',
        'trade',
        'inventory',
        'production',
        'retail',
        'cash',
        'vat',
        'assets',
        'payroll',
        'fop',
        'finance',
        'localtax',
        'fuel',
        'consignment',
        'statements',
        'closing',
        'demo',
        'migration',
      ]);
      for (final m in info.modules) {
        expect(m.label, isNot(m.code), reason: m.code);
      }
    });

    test('rpc.discover covers every method the client calls', () async {
      final discovered = asJsonList(
        JsonReader(await server!.callMap('rpc.discover'))['methods'],
      );
      final names = {
        for (final m in discovered)
          JsonReader(asJsonMap(m)).requireString('name'),
      };
      for (final m in _clientMethods) {
        expect(names, contains(m), reason: 'метод $m відсутній на сервері');
      }
    });
  }, skip: skip);

  group('metadata', () {
    late List<CatalogTypeMeta> catalogs;
    late List<DocumentTypeMeta> documents;
    late List<ReportMeta> reports;
    late Map<String, SubcontoKind> kinds;
    late Set<String> catalogCodes;
    late Set<String> documentCodes;

    setUpAll(() async {
      final api = server!.api;
      catalogs = await api.catalogTypes();
      documents = await api.documentTypes();
      reports = await api.reports();
      kinds = {for (final k in await api.subcontoKinds()) k.code: k};
      catalogCodes = {for (final c in catalogs) c.code};
      documentCodes = {for (final d in documents) d.code};
    });

    /// Checks one field: known kind, resolvable reference, enum options.
    void checkField(String owner, FieldMeta f, JsonMap raw) {
      final where = '$owner.${f.name}';
      expect(_knownKinds, contains(raw['kind']), reason: '$where: вид поля');
      expect(f.label, isNotEmpty, reason: where);
      if (f.kind == FieldKind.enum_) {
        expect(f.enumValues, isNotEmpty, reason: '$where: варіанти');
        for (final e in f.enumValues) {
          expect(e.label, isNotEmpty, reason: '$where=${e.value}');
        }
      }
      if (f.kind != FieldKind.ref) return;
      if (f.isDependent) {
        if (f.refTypeOf case final kindField?) {
          expect(
            raw.containsKey('refType'),
            isFalse,
            reason: '$where: тип визначає поле $kindField',
          );
        }
        return;
      }
      final type = f.refType;
      expect(type, isNotNull, reason: '$where: refType');
      if (f.isDocumentRef) {
        expect(
          type == FieldMeta.anyDocumentRef || documentCodes.contains(type),
          isTrue,
          reason: '$where: документ $type',
        );
      } else {
        expect(catalogCodes, contains(type), reason: '$where: довідник');
        expect(documentCodes, isNot(contains(type)), reason: '$where: refKind');
      }
    }

    List<JsonMap> rawFields(JsonMap owner, String key) => [
      for (final f in asJsonList(owner[key])) asJsonMap(f),
    ];

    test('catalog types: labels, kinds and references', () async {
      final raw = await server!.callList('meta.catalogTypes');
      expect(
        catalogs.map((c) => c.code),
        containsAll([
          'organization',
          'counterparty',
          'contract',
          'item',
          'bank_account',
          'employee',
        ]),
      );
      for (var i = 0; i < catalogs.length; i++) {
        final c = catalogs[i];
        expect(c.label, isNotEmpty);
        expect(c.labelPlural, isNotEmpty);
        expect(c.module, isNotEmpty, reason: c.code);
        final fields = rawFields(raw[i], 'fields');
        for (var j = 0; j < c.fields.length; j++) {
          checkField(c.code, c.fields[j], fields[j]);
        }
      }
      final contract = catalogs.firstWhere((c) => c.code == 'contract');
      expect(contract.orgScoped, isTrue);
      expect(
        catalogs.firstWhere((c) => c.code == 'counterparty').hierarchical,
        isTrue,
      );
    });

    test('document types: fields, tables, based-on sources', () async {
      final raw = await server!.callList('meta.documentTypes');
      for (var i = 0; i < documents.length; i++) {
        final d = documents[i];
        expect(d.label, isNotEmpty, reason: d.code);
        expect(d.module, isNotEmpty, reason: d.code);
        final header = rawFields(raw[i], 'fields');
        for (var j = 0; j < d.fields.length; j++) {
          checkField(d.code, d.fields[j], header[j]);
        }
        final tables = asJsonList(raw[i]['tables']);
        for (var t = 0; t < d.tables.length; t++) {
          final table = d.tables[t];
          expect(table.label, isNotEmpty, reason: '${d.code}.${table.name}');
          final fields = rawFields(asJsonMap(tables[t]), 'fields');
          for (var j = 0; j < table.fields.length; j++) {
            checkField('${d.code}.${table.name}', table.fields[j], fields[j]);
          }
        }
        for (final src in d.basedOn) {
          expect(documentCodes, contains(src), reason: '${d.code} ← $src');
        }
      }
      final closing = documents.firstWhere((d) => d.code == 'month_closing');
      expect(closing.system, isTrue);
      expect(closing.editable, isFalse);
      expect(documents.where((d) => d.system).map((d) => d.code), [
        'month_closing',
      ]);
      final payroll = documents.firstWhere((d) => d.code == 'payroll.accrual');
      expect(
        payroll.fields.firstWhere((f) => f.name == 'period').kind,
        FieldKind.period,
      );
      final sales = documents.firstWhere(
        (d) => d.code == 'trade.sales_invoice',
      );
      expect(sales.numberPrefix, 'РН-');
      expect(sales.basedOn, contains('trade.customer_invoice'));
      final ret = documents.firstWhere(
        (d) => d.code == 'trade.customer_return',
      );
      final sale = ret.fields.firstWhere((f) => f.name == 'sale');
      expect(sale.isDocumentRef, isTrue);
      expect(sale.refType, 'trade.sales_invoice');
    });

    test('reports: parameters are typed, organization comes first', () async {
      final raw = await server!.callList('meta.reports');
      expect(
        reports.map((r) => r.code),
        containsAll(const [
          'trial_balance',
          'account_card',
          'account_analysis',
          'subconto_analysis',
          'chess_sheet',
          'entries_journal',
          'document_movements',
          'trade.settlements',
          'trade.reconciliation_act',
          'trade.sales_gross_profit',
          'inventory.stock_balance',
          'inventory.stock_card',
          'cash.book',
          'cash.bank_statement',
          'vat.register_out',
          'vat.register_in',
          'vat.control',
          'vat.first_event',
          'assets.list',
          'assets.depreciation_sheet',
          'payroll.sheet',
          'payroll.payslip',
          'payroll.tax_report',
          'statements.balance_sheet',
          'statements.income_statement',
          'closing.journal',
        ]),
      );
      for (var i = 0; i < reports.length; i++) {
        final r = reports[i];
        expect(r.label, isNotEmpty, reason: r.code);
        final params = rawFields(raw[i], 'params');
        for (var j = 0; j < r.params.length; j++) {
          checkField('report ${r.code}', r.params[j], params[j]);
        }
        // The client sends the session's `org` to every report, whether the
        // report declares it or not (`defaultReportParams`); a declared one is
        // a reference to the organization.
        final org = r.params.where((p) => p.name == 'org').firstOrNull;
        if (org != null) {
          expect(org.refType, 'organization', reason: r.code);
        }
      }
      final analysis = reports.firstWhere((r) => r.code == 'subconto_analysis');
      final kind = analysis.params.firstWhere((p) => p.name == 'kind');
      expect(kind.kind, FieldKind.enum_);
      // The account kinds come first, then the register analytics.
      expect(
        kind.enumValues.take(kinds.length).map((e) => e.value),
        kinds.keys.toList(),
      );
      final value = analysis.params.firstWhere((p) => p.name == 'value');
      expect(value.refTypeOf, 'kind');
      expect(
        value.resolveFor({'kind': 'counterparty'}, const {}, kinds).refType,
        'counterparty',
      );
      expect(
        value
            .resolveFor({'kind': 'settlement_document'}, const {}, kinds)
            .isDocumentRef,
        isTrue,
      );
      final payslip = reports.firstWhere((r) => r.code == 'payroll.payslip');
      expect(
        payslip.params.firstWhere((p) => p.name == 'period').kind,
        FieldKind.period,
      );
    });

    test('chart of accounts: tree, leaves and subconto kinds', () async {
      final accounts = await server!.api.accounts();
      final byCode = {for (final a in accounts) a.code: a};
      expect(byCode.length, accounts.length, reason: 'коди унікальні');
      for (final a in accounts) {
        expect(['A', 'P', 'AP'], contains(a.kind), reason: a.code);
        if (a.parentCode case final p?) {
          expect(byCode, contains(p), reason: '${a.code} → $p');
          expect(byCode[p]!.isLeaf, isFalse, reason: '$p має субрахунки');
        }
        for (final k in a.subconto) {
          expect(kinds, contains(k), reason: '${a.code}: субконто $k');
        }
      }
      // Hand-checked against Наказ 291: 361 has counterparty + contract.
      expect(byCode['361']!.subconto, ['counterparty', 'contract']);
      expect(byCode['361']!.isLeaf, isTrue);
      expect(byCode['36']!.isLeaf, isFalse);
      expect(byCode['281']!.quantitative, isTrue);
      final search = await server.api.accounts(search: '361');
      expect(search.map((a) => a.code), contains('361'));
      // Subconto kinds of the account resolve to catalog types.
      final drSub1 = const FieldMeta(
        name: 'drSub1',
        label: 'Субконто Дт 1',
        kind: FieldKind.ref,
        subcontoOf: SubcontoOf(accountField: 'dr', index: 1),
      );
      expect(
        drSub1.resolveFor({'dr': '361'}, byCode, kinds).refType,
        'counterparty',
      );
      for (final k in kinds.values) {
        if (k.refType case final t?) {
          expect(catalogCodes, contains(t), reason: 'субконто ${k.code}');
        }
      }
    });

    test('closing steps: ordered, labelled, scoped', () async {
      final steps = await ClosingApi(server!.rpc).steps();
      expect(steps, isNotEmpty);
      for (var i = 1; i < steps.length; i++) {
        expect(steps[i].order >= steps[i - 1].order, isTrue);
      }
      expect(
        steps.map((s) => s.code),
        containsAllInOrder(const [
          'fx_revaluation',
          'assets.depreciation',
          'inventory.costing_check',
          'closing.overhead_allocation',
          'vat.control',
          'payroll.check',
          'close_income_expense',
          'closing.profit_tax',
          'close_79',
        ]),
      );
      for (final s in steps) {
        expect(s.label, isNot(s.code));
      }
    });
  }, skip: skip);

  // The client reads the whole model: an attribute the server publishes and no
  // model reads fails here by name.
  group('completeness of the client models', () {
    late JsonMap model;

    setUpAll(() async => model = await server!.callMap('meta.model'));

    List<JsonMap> rawList(String key) => [
      for (final j in asJsonList(model[key])) asJsonMap(j),
    ];

    test('meta.model: every attribute of fields, enum values, tables, types '
        'and commands is read', () {
      final audit = KeyAudit();
      for (final j in rawList('documentTypes')) {
        DocumentTypeMeta.fromJson(audit.wrapMap(j, 'documentTypes[]'));
      }
      for (final j in rawList('catalogTypes')) {
        CatalogTypeMeta.fromJson(audit.wrapMap(j, 'catalogTypes[]'));
      }
      for (final j in rawList('reports')) {
        ReportMeta.fromJson(audit.wrapMap(j, 'reports[]'));
      }
      for (final j in rawList('policyOptions')) {
        PolicyOptionMeta.fromJson(audit.wrapMap(j, 'policyOptions[]'));
      }
      expect(
        audit.unread(ignore: _serverOnlyKeys),
        isEmpty,
        reason:
            'ключі метаданих, яких не читають моделі клієнта '
            '(lib/core/models): додайте їх до моделі або, якщо ключ потрібен '
            'лише серверу, — до _serverOnlyKeys з поясненням',
      );
      // The audit does report a key that nobody reads: each entry of the
      // ignore-list hides a real one (an entry that matches nothing is stale).
      final everything = audit.unread();
      for (final ignored in _serverOnlyKeys) {
        expect(
          everything.where((k) => k.endsWith(ignored)),
          isNotEmpty,
          reason: 'запис «$ignored» у _serverOnlyKeys нічого не приховує',
        );
      }
      expect(
        everything,
        containsAll(const [
          'documentTypes[].placements',
          'catalogTypes[].fields[].enumValues[].visible',
        ]),
      );
      // The audit is not vacuous: the semantic attributes are there.
      expect(
        audit.seen,
        containsAll(const [
          'documentTypes[].actions[].standard',
          'documentTypes[].actions[].destructive',
          'documentTypes[].standardFields[].role',
          'documentTypes[].related[].kind',
          'documentTypes[].fields[].computed',
          'documentTypes[].fields[].requiredWhen',
          'documentTypes[].fields[].enumValues[].outcome',
          'documentTypes[].tables[].shape.kind',
          'documentTypes[].tables[].shape.rowsBy',
          'documentTypes[].tables[].fields[].currencyOf',
          'catalogTypes[].fields[].semantic',
          'catalogTypes[].fields[].constraints.maxLength',
          'catalogTypes[].fields[].summary',
          'catalogTypes[].searchBy',
          'catalogTypes[].subtyped',
          'catalogTypes[].presentation',
          'catalogTypes[].owner.field',
          'catalogTypes[].actions[].id',
          'reports[].params[].semantic',
        ]),
      );
    });

    test('meta.sections: every attribute of the commands of processors is '
        'read', () async {
      final audit = KeyAudit();
      final raw = await server!.callList('meta.sections', {
        'org': await server.orgId(),
      });
      for (final j in raw) {
        SectionInfo.fromJson(audit.wrapMap(j, 'sections[]'));
      }
      expect(
        audit
            .unread(ignore: _serverOnlyKeys)
            .where((k) => k.contains('.actions[]')),
        isEmpty,
        reason: 'ключі команд обробок, яких не читає CommandMeta',
      );
      expect(audit.seen, contains('sections[].groups[].items[].actions[].id'));
    });

    test('meta.sections: the accounting area of every section is read and '
        'known to the client', () async {
      final audit = KeyAudit();
      final raw = await server!.callList('meta.sections', {
        'org': await server.orgId(),
        'all': true,
      });
      final unknown = <String>[];
      for (final j in raw) {
        final s = SectionInfo.fromJson(audit.wrapMap(j, 'sections[]'));
        if (s.accent == null) {
          unknown.add('${s.code}=${asJsonMap(j)['accent']}');
        }
      }
      expect(audit.seen, contains('sections[].accent'));
      // A new area needs its hue in `DsColors` (until then the section is
      // drawn in the neutral accent).
      expect(unknown, isEmpty, reason: 'облікові ділянки, невідомі клієнту');
    });

    test('every enum value of the model is known to the client', () {
      final unknown = <String>{};
      void check<T>(String where, Object? wire, T? Function(Object?) parse) {
        if (wire != null && parse(wire) == null) unknown.add('$where=$wire');
      }

      void field(String where, JsonMap f) {
        final at = '$where.${f['name']}';
        check('$at semantic', f['semantic'], FieldSemantic.parse);
        check('$at role', f['role'], FieldRole.parse);
        check('$at check', f['check'], FieldCheck.parse);
        for (final v in asJsonList(f['enumValues'])) {
          final value = asJsonMap(v);
          check(
            '$at=${value['value']} outcome',
            value['outcome'],
            ValueOutcome.parse,
          );
        }
      }

      void fields(String where, Object? list) {
        for (final f in asJsonList(list)) {
          field(where, asJsonMap(f));
        }
      }

      void type(JsonMap t) {
        final code = t['code'].toString();
        fields(code, t['fields']);
        fields(code, t['standardFields']);
        for (final raw in asJsonList(t['tables'])) {
          final table = asJsonMap(raw);
          fields('$code.${table['name']}', table['fields']);
          final shape = asJsonMap(table['shape'])['kind'];
          if (shape != 'ROWS' && shape != 'MATRIX') {
            unknown.add('$code.${table['name']} shape=$shape');
          }
          // A matrix the client could not read would degrade to rows.
          expect(
            TableMeta.fromJson(table).shape.isMatrix,
            shape == 'MATRIX',
            reason: '$code.${table['name']}',
          );
        }
        for (final raw in asJsonList(t['actions'])) {
          final a = asJsonMap(raw);
          final wire = a['scope'];
          if (parseWire(CommandScope.values, wire) == null) {
            unknown.add('$code action ${a['id']} scope=$wire');
          }
          check(
            '$code action ${a['id']} standard',
            a['standard'],
            StandardCommand.parse,
          );
        }
        for (final raw in asJsonList(t['related'])) {
          check('$code related', asJsonMap(raw)['kind'], RelatedKind.parse);
        }
      }

      rawList('documentTypes').forEach(type);
      rawList('catalogTypes').forEach(type);
      for (final r in rawList('reports')) {
        fields('report ${r['code']}', r['params']);
      }
      for (final p in rawList('policyOptions')) {
        field('policy ${p['module']}', asJsonMap(p['field']));
      }
      expect(unknown, isEmpty, reason: 'значення переліків, невідомі клієнту');
    });

    test(
      'meta.model is the same model as the separate meta.* methods',
      () async {
        final api = server!.api;
        final answer = await api.metaModel();
        // An artifact's etag is its version; the same etag gets «not modified».
        expect(answer.etag, startsWith('e1:'));
        final again = await api.metaModel(etag: answer.etag);
        expect((again.notModified, again.etag), (true, answer.etag));
        final m = await api.model();
        expect(m.livrVersion, isNotEmpty);
        expect(m.livrRules, contains('required'));
        expect(
          m.documentTypes.map((t) => t.code),
          (await api.documentTypes()).map((t) => t.code),
        );
        expect(
          m.catalogTypes.map((t) => t.code),
          (await api.catalogTypes()).map((t) => t.code),
        );
        expect(
          m.reports.map((r) => r.code),
          (await api.reports()).map((r) => r.code),
        );
        expect(
          m.subcontoKinds.map((k) => k.code),
          (await api.subcontoKinds()).map((k) => k.code),
        );
        expect(m.registers, isNotEmpty);
        expect(m.processors, isNotEmpty);
        // What the builders will rely on: the standard commands and details.
        final sales = m.documentType('trade.sales_invoice')!;
        expect(
          sales.actions.map((a) => a.id),
          containsAll(const [
            'create',
            'copy',
            'edit',
            'markDeletion',
            'post',
            'unpost',
          ]),
        );
        expect(sales.action('unpost')!.destructive, isTrue);
        expect(sales.action('unpost')!.confirm, isNotEmpty);
        expect(sales.action('post')!.standard, StandardCommand.post);
        expect(sales.fieldByRole(FieldRole.date)!.name, 'date');
        expect(sales.fieldByRole(FieldRole.counterparty)!.name, 'counterparty');
        expect(sales.standardFields.map((f) => f.role), [
          FieldRole.number,
          FieldRole.date,
          FieldRole.org,
          FieldRole.comment,
        ]);
        final counterparty = m.catalogType('counterparty')!;
        expect(counterparty.summaryFields, isNotEmpty);
        expect(counterparty.searchBy, isNotEmpty);
        expect(
          m.catalogType('contract')!.owner!.types,
          contains('counterparty'),
        );
        final timeSheet = m.documentType('hr.time_sheet')!;
        expect(timeSheet.tables.any((t) => t.shape.isMatrix), isTrue);
      },
    );

    test('fieldStates and availableActions of documents and catalog items: '
        'every key is read, every action is a command of the type', () async {
      final org = await server!.orgId();
      final audit = KeyAudit(dynamicKeys: const {'fieldStates'});
      final docTypes = {
        for (final j in rawList('documentTypes'))
          DocumentTypeMeta.fromJson(j).code: DocumentTypeMeta.fromJson(j),
      };
      final catTypes = [
        for (final j in rawList('catalogTypes')) CatalogTypeMeta.fromJson(j),
      ];
      final problems = <String>[];

      void instance(String what, JsonMap raw, List<CommandMeta> commands) {
        // Always present where the contract promises them, {} when empty.
        if (!raw.containsKey('fieldStates')) {
          problems.add('$what: немає fieldStates');
        }
        final states = FieldStates.fromJson(
          audit.wrap(raw['fieldStates'], 'fieldStates'),
        );
        for (final path in states.paths) {
          final parts = path.split('/');
          final ok =
              parts.length == 1 ||
              // `<table>/*/<field>` is a state of the column for all its rows:
              // the «the cell has an explanation» marker (engine
              // field_states.rs).
              (parts.length == 3 &&
                  (int.tryParse(parts[1]) != null || parts[1] == '*'));
          if (!ok) problems.add('$what: шлях fieldStates «$path»');
        }
        final actions = AvailableActions.fromJson(
          audit.wrap(raw['availableActions'], 'availableActions'),
        );
        final ids = {for (final c in commands) c.id};
        for (final a in actions.items) {
          if (!ids.contains(a.id)) {
            problems.add('$what: дія «${a.id}» не є командою типу');
          }
          if (!a.enabled && a.reason == null) {
            problems.add('$what: дія «${a.id}» недоступна без причини');
          }
        }
      }

      // Checks a few documents of every type from the demo year (closed and
      // locked).
      final list = await server.callMap('doc.list', {
        'org': org,
        'limit': 1000,
      });
      final perType = <String, int>{};
      var documents = 0;
      for (final row in asJsonList(list['items'])) {
        final item = asJsonMap(row);
        final type = item['type'].toString();
        if ((perType[type] = (perType[type] ?? 0) + 1) > 3) continue;
        final raw = await server.callMap('doc.get', {'id': item['id']});
        final meta = docTypes[type]!;
        instance('doc.get $type', raw, meta.actions);
        if (perType[type] == 1) {
          final doc = Document.fromJson(raw);
          final recalc = await server.callMap('doc.recalculate', {
            'doc': doc.toJson(),
          });
          instance('doc.recalculate $type', recalc, meta.actions);
        }
        documents++;
      }
      expect(documents, greaterThan(20));

      // A new draft: states and actions of an unsaved document.
      final draft = await server.api.docNew('trade.sales_invoice', org);
      final recalculated = await server.callMap('doc.recalculate', {
        'doc': draft.toJson(),
      });
      instance(
        'doc.recalculate (new) sales_invoice',
        recalculated,
        docTypes['trade.sales_invoice']!.actions,
      );
      final draftActions = AvailableActions.fromJson(
        recalculated['availableActions'],
      );
      expect(draftActions.isEnabled('edit'), isTrue);
      expect(draftActions.isEnabled('unpost'), isFalse);
      expect(draftActions.reasonOf('unpost'), isNotEmpty);

      // Checks a few catalog items of every type.
      var items = 0;
      for (final meta in catTypes) {
        final page = await server.api.catalogList(
          type: meta.code,
          org: meta.orgScoped ? org : null,
          limit: 3,
        );
        for (final listed in page.items) {
          if (listed.isGroup) continue;
          final raw = await server.callMap('catalog.get', {
            'type': meta.code,
            'id': listed.id,
          });
          instance('catalog.get ${meta.code}', raw, meta.actions);
          items++;
        }
      }
      expect(items, greaterThan(20));

      expect(problems, isEmpty);
      expect(
        audit.unread(),
        isEmpty,
        reason:
            'ключі fieldStates / availableActions, яких не читають '
            'FieldState і AvailableAction',
      );
      // The check is not vacuous: the locked demo year gives states and
      // reasons.
      expect(
        audit.seen,
        containsAll(const [
          'fieldStates.*.readOnly',
          'fieldStates.*.visible',
          'availableActions[].id',
          'availableActions[].enabled',
          'availableActions[].reason',
        ]),
      );
    });

    test('1001 details: code, rule, params, pointer — and the pointer gives '
        'the same place as the path', () async {
      final org = await server!.orgId();
      Future<RpcException> failure(Future<Object?> Function() call) async {
        try {
          await call();
        } on RpcException catch (e) {
          return e;
        }
        fail('очікувалась помилка 1001');
      }

      void sameShape(RpcException e, ValidationForm form) {
        expect(e.code, RpcErrorCode.validation);
        final raw = asJsonList(asJsonMap(e.data)['messages']);
        expect(raw, isNotEmpty);
        for (final m in raw) {
          final message = asJsonMap(m);
          expect(message.keys.toSet(), {
            'field',
            'message',
            'code',
            'rule',
            'params',
            'pointer',
          }, reason: 'ключі повідомлення 1001: $message');
          // The two shapes of one message address the same place.
          ValidationError only(JsonMap one) => ValidationErrors.of(
            RpcException(
              code: e.code,
              message: e.message,
              data: {
                'messages': [one],
              },
            ),
            form: form,
          ).all.single;
          final byPath = only({
            'field': message['field'],
            'message': message['message'],
          });
          final byPointer = only({
            'message': message['message'],
            'pointer': message['pointer'],
          });
          expect(byPointer.key, byPath.key, reason: '$message');
        }
      }

      // A catalog item without a name and with a field that is too long.
      final item = await failure(
        () => server.rpc.call('catalog.save', {
          'type': 'counterparty',
          'item': {
            'name': '',
            'data': {'kind': 'LEGAL', 'ipn': '1' * 20},
          },
        }),
      );
      sameShape(item, ValidationForm.catalogItem);
      final itemErrors = ValidationErrors.of(
        item,
        form: ValidationForm.catalogItem,
      );
      expect(itemErrors.fieldMessage('name'), isNotNull);
      expect(itemErrors.forField('ipn').single.code, isNotNull);

      // A document posted without its required fields and with a bad row.
      final draft = await server.api.docNew('trade.sales_invoice', org);
      final doc = draft.withRowInserted('goods', 0, const {'qty': 'abc'});
      final posted = await failure(
        () => server.rpc.call('doc.save', {'doc': doc.toJson(), 'post': true}),
      );
      sameShape(posted, ValidationForm.document);
      final docErrors = ValidationErrors.of(
        posted,
        form: ValidationForm.document,
      );
      expect(docErrors.tables, contains('goods'));
      expect(docErrors.forTable('goods').first.row, 0);
      expect(docErrors.first, isNotNull);
    });
  }, skip: skip);
}

/// Metadata keys that only the server needs; a model of the client must read
/// every other key (matched by the end of the path).
const _serverOnlyKeys = [
  // Where a type or a report sits in the sections of the menu. The server
  // resolves the placements for the organization and gives the client the
  // result in `meta.sections` (`SectionInfo`).
  '].placements',
  // The profile condition of an enum value. The client never evaluates
  // conditions over the profile of an organization: an
  // instance gets the offered values in `fieldStates.<field>.options`, and
  // `EnumValue.hiddenHint` says why a value is not offered.
  'enumValues[].visible',
  // The profile condition of a type or a field (`App::applicability`) works the
  // same way: the server applies it and gives the client the result
  // (`meta.sections`, `fieldStates`, the reasons of the closing steps).
  '].applies',
  // The permission code of a command (`x-access` of its method). The client
  // names no permission code (the rule ACCESS of
  // test/architecture/builders_test.dart): a command it may not run comes
  // disabled, with its reason in `availableActions`.
  'actions[].permission',
  // An enum value's condition on the other fields of the form. As with
  // `visible`, the offered values come in `fieldStates`.
  'enumValues[].when',
  // The quick card of a new item always holds such a field: the server puts it
  // into `quickFields`.
  'fields[].affectsPosting',
  // Which module derives the field, and which part of a composite value it is.
  // The server derives and marks it (`manualFields`), and the client shows the
  // mark.
  'derive.module',
  'derive.part',
  // The column a cost column is the rest of: computed by the posting; the
  // client needs only which columns and totals are costs.
  'costColumns[].restOf',
  // Splitting a row between cost addresses: a screen of another edition.
  'fields[].split',
];
