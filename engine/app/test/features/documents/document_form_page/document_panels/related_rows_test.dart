// Tests «Пов'язані документи»: how the client reads the response of `links.get`
// and lays out the rows of the tree: groups by kind only under a document with
// two groups or more, «ще N…», and repeats with their first appearance.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/documents/document_form_page/document_panels/related_rows.dart';

JsonMap _node(
  String id, {
  Map<String, Object?>? link,
  List<JsonMap> children = const [],
  Map<String, Object?> extra = const {},
}) => {
  'id': id,
  'type': 'trade.sales_invoice',
  'typeLabel': 'Реалізація товарів і послуг',
  'number': id.toUpperCase(),
  'date': '2026-03-15',
  'status': 'POSTED',
  'deletionMark': false,
  'total': '100.00',
  'current': false,
  'link': ?link,
  'children': children,
  ...extra,
};

Map<String, Object?> _link(String kind, {String? field, String? label}) => {
  'kind': kind,
  'field': field,
  'fieldLabel': label,
  'also': <String>[],
};

/// The text of each row, indented two spaces per level.
List<String> _lines(RelatedRows rows) {
  final out = <String>[];
  void walk(List<RelatedRow> list, int depth) {
    for (final r in list) {
      final text = switch (r) {
        RelatedDocRow(:final doc) => doc.id + (doc.isRepeat ? ' ↑' : ''),
        final RelatedGroupRow g => g.label,
        final RelatedMoreRow m => m.label,
      };
      out.add('${'  ' * depth}$text');
      walk(r.children, depth + 1);
    }
  }

  walk(rows.roots, 0);
  return out;
}

void main() {
  group('the answer', () {
    test('a node reads its link, payment, settlement, repeat and «more»', () {
      final forest = RelatedForest.fromJson({
        'roots': [
          _node(
            'rp-12',
            extra: {
              'payment': {'paid': '900.00', 'total': '1200.00'},
              'more': [
                {'kind': 'PAYS', 'count': 3},
                {'settlement': true, 'count': 1},
                {'kind': 'NEW_KIND', 'count': 9},
                {'kind': 'PAYS', 'count': 0},
              ],
            },
            children: [
              _node(
                'nb-4',
                link: {
                  ..._link(
                    'PAYS',
                    field: 'invoice',
                    label: 'Рахунок на оплату',
                  ),
                  'also': ['BASED_ON', 'NEW_KIND'],
                },
              ),
              _node(
                'nb-5',
                extra: {
                  'settlement': {'amount': '300.00'},
                },
              ),
              _node(
                'nb-6',
                link: _link('PAYS'),
                extra: {'repeatOf': 'nb-6', 'current': true},
              ),
            ],
          ),
        ],
      });
      expect(forest.roots, hasLength(1));
      final invoice = forest.roots.single;
      expect(invoice.link, isNull);
      expect(invoice.payment?.paid, '900.00');
      expect(invoice.payment?.total, '1200.00');
      // An unknown kind and an empty group are not a «more».
      expect(
        [for (final m in invoice.more) (m.group, m.count)],
        [(const LinkGroup(LinkKind.pays), 3), (const SettlementGroup(), 1)],
      );

      final [paid, settled, repeat] = invoice.children;
      expect(paid.link?.kind, LinkKind.pays);
      expect(paid.link?.field, 'invoice');
      expect(paid.link?.fieldLabel, 'Рахунок на оплату');
      // A kind that this client does not know is left out, not treated as an
      // error.
      expect(paid.link?.also, [LinkKind.basedOn]);
      expect(paid.link!.has(LinkKind.basedOn), isTrue);
      expect(paid.link!.has(LinkKind.corrects), isFalse);
      expect(settled.settlement, '300.00');
      expect(settled.link, isNull);
      expect(RelatedGroup.of(settled), const SettlementGroup());
      expect(repeat.isRepeat, isTrue);
      expect(repeat.current, isTrue);
      // The first appearance is the one without repeatOf.
      expect(forest.find('nb-6'), isNull);
      expect(forest.find('nb-4'), same(paid));
    });

    test('a link of a kind this client does not know is no link', () {
      final node = RelatedNode.fromJson(
        _node('x', link: _link('SOMETHING_NEW')),
      );
      expect(node.link, isNull);
      expect(RelatedGroup.of(node), isNull);
    });

    test('an answer without roots is not an answer of links.get', () {
      expect(
        () => RelatedForest.fromJson({'tree': _node('rp-12')}),
        throwsFormatException,
      );
    });

    test('alone: one root without children', () {
      expect(
        RelatedForest.fromJson({
          'roots': [_node('rn-1')],
        }).isAlone,
        isTrue,
      );
      // The server cut all its children, so it is not alone.
      expect(
        RelatedForest.fromJson({
          'roots': [
            _node(
              'rn-1',
              extra: {
                'more': [
                  {'kind': 'PAYS', 'count': 2},
                ],
              },
            ),
          ],
        }).isAlone,
        isFalse,
      );
    });

    test('the group of «ще N…» goes to the server as it came', () {
      expect(const LinkGroup(LinkKind.taxDocument).toJson(), {
        'kind': 'TAX_DOCUMENT',
      });
      expect(const SettlementGroup().toJson(), {'settlement': true});
    });
  });

  group('the rows', () {
    test('children of one kind stand under the document, without a group', () {
      final rows = RelatedRows.of(
        RelatedForest.fromJson({
          'roots': [
            _node(
              'rp-12',
              children: [
                _node('nb-4', link: _link('PAYS')),
                _node('nb-5', link: _link('PAYS')),
              ],
            ),
          ],
        }),
      );
      expect(_lines(rows), ['rp-12', '  nb-4', '  nb-5']);
    });

    test('children of several kinds: a group a kind, in the order of the '
        'server, with the count of its documents and «ще N…»', () {
      final rows = RelatedRows.of(
        RelatedForest.fromJson({
          'roots': [
            _node(
              'rp-12',
              extra: {
                'more': [
                  {'kind': 'PAYS', 'count': 3},
                ],
              },
              children: [
                _node('nb-4', link: _link('PAYS')),
                _node('nb-5', link: _link('PAYS')),
                _node('rn-1', link: _link('BASED_ON')),
                _node(
                  'nb-9',
                  extra: {
                    'settlement': {'amount': '50.00'},
                  },
                ),
              ],
            ),
          ],
        }),
      );
      expect(_lines(rows), [
        'rp-12',
        '  Оплати (5)',
        '    nb-4',
        '    nb-5',
        '    ще 3…',
        '  Введено на підставі (1)',
        '    rn-1',
        '  За розрахунками (1)',
        '    nb-9',
      ]);
      final more = rows.all.whereType<RelatedMoreRow>().single;
      expect(more.offset, 2);
      expect(more.doc.id, 'rp-12');
      expect(more.group, const LinkGroup(LinkKind.pays));
    });

    test('one kind cut by the server: «ще N…» right under the document', () {
      final rows = RelatedRows.of(
        RelatedForest.fromJson({
          'roots': [
            _node(
              'pn-1',
              extra: {
                'more': [
                  {'kind': 'CONSOLIDATES', 'count': 5},
                ],
              },
              children: [_node('rn-1', link: _link('CONSOLIDATES'))],
            ),
          ],
        }),
      );
      expect(_lines(rows), ['pn-1', '  rn-1', '  ще 5…']);
    });

    test('the documents «ще N…» brought follow the first ones; what is left '
        'is the new «ще N…»', () {
      final forest = RelatedForest.fromJson({
        'roots': [
          _node(
            'pn-1',
            extra: {
              'more': [
                {'kind': 'CONSOLIDATES', 'count': 5},
              ],
            },
            children: [_node('rn-1', link: _link('CONSOLIDATES'))],
          ),
        ],
      });
      final key = RelatedRows.loadedKey(
        'pn-1',
        const LinkGroup(LinkKind.consolidates),
      );
      RelatedNode doc(String id) =>
          RelatedNode.fromJson(_node(id, link: _link('CONSOLIDATES')));
      final some = RelatedRows.of(
        forest,
        loaded: {
          key: (children: [doc('rn-2'), doc('rn-3')], more: 3),
        },
      );
      expect(_lines(some), ['pn-1', '  rn-1', '  rn-2', '  rn-3', '  ще 3…']);
      expect(some.all.whereType<RelatedMoreRow>().single.offset, 3);
      final all = RelatedRows.of(
        forest,
        loaded: {
          key: (children: [doc('rn-2')], more: 0),
        },
      );
      expect(_lines(all), ['pn-1', '  rn-1', '  rn-2']);
    });

    test('a document under two documents: shown under each, the second a '
        'repeat without children; the first show is known by its id; the '
        'keys are unique', () {
      final rows = RelatedRows.of(
        RelatedForest.fromJson({
          'roots': [
            _node(
              'rn-1',
              children: [
                _node(
                  'pn-1',
                  link: _link('CONSOLIDATES'),
                  children: [_node('rk-1', link: _link('CORRECTS'))],
                ),
              ],
            ),
            _node(
              'rn-2',
              children: [
                _node(
                  'pn-1',
                  link: _link('CONSOLIDATES'),
                  extra: {'repeatOf': 'pn-1'},
                ),
              ],
            ),
          ],
        }),
      );
      expect(_lines(rows), ['rn-1', '  pn-1', '    rk-1', 'rn-2', '  pn-1 ↑']);
      expect(rows.firstShow['pn-1'], 'rn-1/pn-1');
      final keys = [for (final r in rows.all) r.key];
      expect(keys.toSet(), hasLength(keys.length));
    });
  });

  test('every kind has both names (the exhaustive switch)', () {
    for (final k in LinkKind.values) {
      expect(k.label, isNotEmpty, reason: k.wire);
      expect(k.groupLabel, isNotEmpty, reason: k.wire);
    }
    expect(LinkKind.taxDocument.wire, 'TAX_DOCUMENT');
    expect(LinkKind.basedOn.wire, 'BASED_ON');
  });
}
