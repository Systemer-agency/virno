import 'dart:math';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/bank/bank_api.dart';
import 'package:oblik/features/bank/bank_models.dart';

import '../../support/fake_rpc.dart';

Uint8List bytes(List<int> b) => Uint8List.fromList(b);

void main() {
  group('confidence', () {
    test('accepts whole percent (server), fractions and strings', () {
      expect(parseConfidence(0.95), Decimal.parse('0.95'));
      expect(parseConfidence('0.8'), Decimal.parse('0.8'));
      expect(parseConfidence(1.0), Decimal.parse('1'));
      // mod-cash sends integers 0..100: 1 means 1 %, not 100 %.
      expect(parseConfidence(1), Decimal.parse('0.01'));
      expect(parseConfidence(0), Decimal.parse('0'));
      expect(parseConfidence(100), Decimal.parse('1'));
      expect(parseConfidence(95), Decimal.parse('0.95'));
      expect(parseConfidence('62.5'), Decimal.parse('0.625'));
      expect(parseConfidence(250), Decimal.parse('1'));
      expect(parseConfidence(null), isNull);
      expect(parseConfidence('висока'), isNull);
      expect(parseConfidence(-1), isNull);
    });

    LineMatch m(String kind, Object? c) =>
        LineMatch.fromJson({'kind': kind, 'confidence': c});

    test('percent text rounds half away from zero', () {
      expect(m('invoice', 0.955).confidenceText, '96 %');
      expect(m('invoice', 0.954).confidenceText, '95 %');
      expect(m('invoice', 100).confidenceText, '100 %');
      expect(m('invoice', 85).confidenceText, '85 %');
      expect(m('invoice', null).confidenceText, '');
    });

    test('levels: ≥ 90 % high, ≥ 60 % medium, else low; unmatched is none', () {
      expect(m('invoice', 0.9).level, ConfidenceLevel.high);
      expect(m('invoice', 0.89).level, ConfidenceLevel.medium);
      expect(m('invoice', 0.6).level, ConfidenceLevel.medium);
      expect(m('invoice', 0.59).level, ConfidenceLevel.low);
      expect(m('unknown', 0.99).level, ConfidenceLevel.none);
      expect(m('skipped', 0.99).level, ConfidenceLevel.none);
      expect(m('tax', 0).level, ConfidenceLevel.none);
    });

    test('mod-cash match kinds', () {
      const kinds = {
        'counterparty': MatchKind.counterparty,
        'invoice': MatchKind.invoice,
        'tax': MatchKind.tax,
        'bankFee': MatchKind.fee,
        'salary': MatchKind.salary,
        'accountable': MatchKind.accountable,
        'loan': MatchKind.loan,
        'cash': MatchKind.cash,
        'ownAccount': MatchKind.ownTransfer,
        'currencyPurchase': MatchKind.currency,
        'vatTopup': MatchKind.seaTopup,
        'skipped': MatchKind.skipped,
        'unknown': MatchKind.none,
      };
      for (final e in kinds.entries) {
        expect(MatchKind.parse(e.key), e.value, reason: e.key);
        expect(m(e.key, 90).kindLabel, isNotEmpty, reason: e.key);
      }
      expect(m('loan', 70).isRecognized, isTrue);
      expect(m('unknown', 0).isRecognized, isFalse);
      expect(m('skipped', 0).isRecognized, isFalse);
      expect(MatchKind.parse(null), MatchKind.none);
    });

    test('kinds of newer servers keep their wire name', () {
      final x = m('crypto', 70);
      expect(x.kind, MatchKind.other);
      expect(x.kindLabel, 'crypto');
      expect(x.isRecognized, isTrue);
    });
  });

  group('statement lines', () {
    StatementLine line(Map<String, Object?> j) => StatementLine.fromJson(1, j);

    test('direction synonyms and counterparty representation', () {
      expect(line({'direction': 'IN'}).direction, TxDirection.incoming);
      expect(line({'direction': 'DEBIT'}).direction, TxDirection.outgoing);
      expect(line({'direction': '?'}).direction, TxDirection.unknown);
      expect(
        line({r'counterparty$': 'ТОВ «Альфа»', 'counterparty': 'id'})
            .counterparty,
        'ТОВ «Альфа»',
      );
      expect(
        line({'counterparty': 'ФОП Іваненко'}).counterparty,
        'ФОП Іваненко',
      );
      expect(
        line({'counterparty': '0192f000-0000-7000-8000-0000000000a1'})
            .counterparty,
        '',
      );
    });

    test('a malformed amount fails parsing instead of showing garbage', () {
      expect(() => line({'amount': '12,5 грн'}), throwsFormatException);
    });

    test('summary: the server\'s totals and the rounded recognition share', () {
      final lines = [
        line({
          'amount': '0.10',
          'direction': 'IN',
          'match': {'kind': 'invoice'},
        }),
        line({
          'amount': '0.20',
          'direction': 'IN',
          'match': {'kind': 'counterparty'},
        }),
        line({
          'amount': '99.99',
          'direction': 'OUT',
          'match': {'kind': 'unknown'},
        }),
      ];
      // The totals are the server's `summary.totalIn` / `totalOut`, as given;
      // the counts cover the lines shown.
      final s = StatementSummary(
        lines,
        ServerStatementSummary.fromJson({
          'totalIn': '0.30',
          'totalOut': '99.99',
        }),
      );
      expect(s.incoming, '0.30');
      expect(s.outgoing, '99.99');
      expect(s.recognized, 2);
      expect(s.recognizedPercent, 67); // 66.67
      expect(StatementSummary(const [], null).recognizedPercent, 0);
      expect(StatementSummary(lines, null).incoming, isNull);
    });

    test('property: recognition share equals round-half-up of the ratio', () {
      final rnd = Random(11);
      for (var i = 0; i < 500; i++) {
        final n = 1 + rnd.nextInt(200);
        final k = rnd.nextInt(n + 1);
        final lines = [
          for (var j = 0; j < n; j++)
            line({
              'amount': '1.00',
              'match': {'kind': j < k ? 'invoice' : 'unknown'},
            }),
        ];
        // Integer reference: floor((200k + n) / 2n) == round-half-up(100k/n).
        final expected = (100 * k * 2 + n) ~/ (2 * n);
        expect(StatementSummary(lines, null).recognizedPercent, expected);
        expect(expected, inInclusiveRange(0, 100));
      }
    });

    test('import result tolerates plain and structured skipped items', () {
      final r = ImportResult.fromJson({
        'created': ['a', 'b'],
        'skipped': [
          {'index': 4, 'message': 'Дублікат'},
          'Не розпізнано',
        ],
      });
      expect(r.created, ['a', 'b']);
      expect(r.skipped.first.line, 4);
      expect(r.skipped.first.reason, 'Дублікат');
      expect(r.skipped.last.line, isNull);
    });
  });

  group('BankApi', () {
    test('sends base64 content and numbers lines from 1', () async {
      final rpc = FakeRpc()
        ..onValue('cash.bankStatement.preview', {
          'lines': [
            {'amount': '1.00'},
            {'amount': '2.00'},
          ],
        });
      final lines = await BankApi(rpc).parseStatement(
        org: 'o',
        bankAccount: 'b',
        content: bytes([0x31, 0x43]),
      );
      expect(rpc.lastParams('cash.bankStatement.preview'), {
        'org': 'o',
        'bankAccount': 'b',
        'content': 'MUM=',
        'format': '1c',
      });
      expect([for (final l in lines.lines) l.index], [1, 2]);
    });

    test('loads created documents in one batch and keeps failures', () async {
      final rpc = FakeRpc()
        ..on('doc.get', (p) {
          if (p['id'] == 'missing') {
            throw const RpcException(
              code: RpcErrorCode.notFound,
              message: 'Документ не знайдено',
            );
          }
          return {
            'id': p['id'],
            'type': 'cash.bank_receipt',
            'org': 'o',
            'date': '2026-03-03',
            'number': 'БН-1',
          };
        });
      final docs = await BankApi(rpc).loadDocuments(['ok', 'missing']);
      expect(docs.first.doc?.number, 'БН-1');
      expect(docs.last.doc, isNull);
      expect(docs.last.error, 'Документ не знайдено');
      expect(await BankApi(rpc).loadDocuments(const []), isEmpty);
    });
  });
}
