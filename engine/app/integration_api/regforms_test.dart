// «Регламентована звітність» against a live ledgerd through the client's own
// RegformsApi: the registered forms parse, every form builds for the periods
// the grid offers, the journal parses, and «Перевірити файл…» checks the
// official samples of engine/crates/regforms/xsd (and rejects a broken one)
// against the XSD embedded in the server.
@Tags(['integration'])
library;

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/regforms/regforms_api.dart';
import 'package:oblik/features/regforms/regforms_models.dart';

import 'support/live_server.dart';

/// `engine/crates/regforms/xsd` of the repository (the suite runs from `engine/app/`).
Directory get _xsd => Directory('../crates/regforms/xsd');

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('regforms', () {
    late RegformsApi api;
    late String org;

    setUpAll(() async {
      api = RegformsApi(server!.rpc);
      org = await server.orgId();
    });

    test('the registered forms parse and have periods and states', () async {
      final forms = await api.forms();
      for (final f in forms) {
        expect(f.code, matches(RegExp(r'^[JFS]\d{7}$')), reason: f.code);
        expect(f.title, isNotEmpty, reason: f.code);
        expect(f.periodKinds, isNotEmpty, reason: '${f.code}: періоди');
        expect(f.states, contains(RegformDocState.original), reason: f.code);
      }
    });

    test('every form builds for the periods the grid offers', () async {
      final forms = await api.forms();
      final year = await server!.demoYear();
      for (final f in forms.where((f) => f.perDocument == null)) {
        final periods = f.periodsOf(year);
        if (periods.isEmpty) continue;
        final RegBuild b;
        try {
          b = await api.build(
            RegRequest(org: org, form: f.code, period: periods.last),
          );
        } on RpcException catch (e) {
          // If data is missing that the form cannot be made without (the tax
          // office of the organization), it is a field error; a form that does
          // not apply to this organization (F0103309 of an FOP for a company)
          // is a business rule. Either way the result is a Ukrainian text, not
          // a crash.
          expect(
            e.code,
            anyOf(RpcErrorCode.validation, RpcErrorCode.businessRule),
            reason: '${f.code}: $e',
          );
          expect(e.message, isNotEmpty);
          continue;
        }
        expect(b.form, f.code);
        expect(b.period, isNotEmpty);
        // Either a package or the reasons it cannot be made yet.
        expect(
          b.files.isNotEmpty || b.issues.isNotEmpty,
          isTrue,
          reason: '${f.code} ${periods.last}',
        );
        for (final file in b.files) {
          expect(file.xml, startsWith('<?xml'), reason: file.fileName);
          expect(file.fileName.toUpperCase(), endsWith('.XML'));
        }
      }
    });

    test('the journal of submissions parses', () async {
      final year = await server!.demoYear();
      final journal = await api.submissions(org: org, year: year);
      for (final s in journal) {
        expect(s.id, isNotEmpty);
        expect(s.fileName, isNotEmpty);
        expect(s.regPeriod, isNotNull, reason: s.period);
      }
    });

    test('«Перевірити файл…»: the official samples are valid', () async {
      final samples = [
        for (final dir in _xsd.listSync().whereType<Directory>())
          for (final f in dir.listSync().whereType<File>())
            if (f.path.endsWith('.xml')) f,
      ];
      expect(
        samples,
        isNotEmpty,
        reason: 'engine/crates/regforms/xsd/*/sample*.xml',
      );
      for (final f in samples) {
        final r = await api.validate(base64: base64Encode(f.readAsBytesSync()));
        expect(
          r.valid,
          isTrue,
          reason: '${f.path}: ${r.all.map((v) => v.message).join('; ')}',
        );
        expect(r.form, isNotNull, reason: f.path);
      }
    });

    test('«Перевірити файл…»: a broken file gets human messages', () async {
      final sample = File('${_xsd.path}/J0200126/sample.xml');
      final bytes = sample.readAsBytesSync();
      // A UTF-8 BOM in front: the DPS requires windows-1251 without BOM.
      final r = await api.validate(
        base64: base64Encode([0xEF, 0xBB, 0xBF, ...bytes]),
        fileName: 'decl.xml',
      );
      expect(r.valid, isFalse);
      expect(r.all.map((v) => v.message).join('\n'), contains('BOM'));
      // Text with a value out of its type.
      final text = latin1.decode(bytes);
      final broken = text.replaceFirstMapped(
        RegExp(r'<R11GB>(\d+)</R11GB>'),
        (m) => '<R11GB>${m[1]}.69</R11GB>',
      );
      expect(broken, isNot(text), reason: 'R11GB є у зразку');
      final r2 = await api.validate(xml: broken);
      expect(r2.valid, isFalse);
      expect(
        r2.violations.map((v) => '${v.field} ${v.message}').join('\n'),
        contains('R11GB'),
      );
    });

    test('an unknown form or a wrong period is a field error (1001)', () async {
      try {
        await api.build(
          RegRequest(
            org: org,
            form: 'J0000000',
            period: const RegPeriod.month(2026, 1),
          ),
        );
        fail('очікувалась помилка');
      } on RpcException catch (e) {
        expect(e.code, anyOf(RpcErrorCode.validation, RpcErrorCode.notFound));
        expect(e.message, isNotEmpty);
      }
    });
  }, skip: skip);
}
