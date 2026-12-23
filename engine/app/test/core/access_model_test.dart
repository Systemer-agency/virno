// What the server says about the user's rights, as the client reads it: the
// menu of every section (`MenuAccess`), the commands of a list over those of
// its row (`AvailableActions.over`), `refAccess` of a form and a row's `access`
// from `changes.since`. No permission code is read anywhere.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/models/sections.dart';

SectionInfo _section(String code, List<SectionItem> items) => SectionInfo(
  code: code,
  label: code,
  order: 0,
  groups: [SectionGroup(code: 'g', label: 'g', items: items)],
);

void main() {
  group('MenuAccess', () {
    final access = MenuAccess([
      _section('money', const [
        SectionItem(
          kind: MenuItemKind.document,
          code: 'cash.receipt',
          label: 'ПКО',
        ),
        SectionItem(
          kind: MenuItemKind.report,
          code: 'cash.book',
          label: 'Касова книга',
        ),
      ]),
      _section('catalogs', const [
        SectionItem(
          kind: MenuItemKind.catalog,
          code: 'counterparty',
          label: 'Контрагенти',
        ),
      ]),
    ]);

    test('shows what the menu has, by its kind', () {
      expect(access.showsDocument('cash.receipt'), isTrue);
      expect(access.showsReport('cash.book'), isTrue);
      expect(access.showsCatalog('counterparty'), isTrue);
      // The same code of another kind is a different object.
      expect(access.showsReport('cash.receipt'), isFalse);
      expect(access.showsDocument('trade.sale'), isFalse);
      expect(
        access.shows((kind: MenuItemKind.processor, code: 'closing.month')),
        isFalse,
      );
    });

    test('a filter of document types keeps the viewable ones in order', () {
      expect(
        access.viewableDocuments(['trade.sale', 'cash.receipt', 'cash.x']),
        ['cash.receipt'],
      );
      expect(access.viewableDocuments(['trade.sale']), isEmpty);
    });
  });

  group('AvailableActions.over', () {
    test('the row says its commands, the list the rest', () {
      final row = AvailableActions.fromJson([
        {'id': 'post', 'enabled': false, 'reason': 'Проведений'},
      ]);
      final list = AvailableActions.fromJson([
        {'id': 'post', 'enabled': true},
        {'id': 'copy', 'enabled': false, 'reason': 'Немає права «Створення»'},
      ]);
      final both = row.over(list);
      expect(both.isEnabled('post'), isFalse);
      expect(both.reasonOf('post'), 'Проведений');
      expect(both.isEnabled('copy'), isFalse);
      expect(both.reasonOf('copy'), 'Немає права «Створення»');
      expect(both.isEnabled('print'), isTrue);
    });

    test('a list without commands changes nothing; a row without them takes '
        'the list', () {
      final row = AvailableActions.fromJson([
        {'id': 'post', 'enabled': true},
      ]);
      expect(identical(row.over(AvailableActions.unknown), row), isTrue);
      final list = AvailableActions.fromJson([
        {'id': 'create', 'enabled': false, 'reason': 'Немає права'},
      ]);
      final taken = AvailableActions.unknown.over(list);
      expect(taken.known, isTrue);
      expect(taken.reasonOf('create'), 'Немає права');
    });
  });

  group('RefAccess', () {
    test('lists the kinds the user cannot open or create, with the reason', () {
      final access = RefAccess.fromJson([
        {
          'refType': 'employee',
          'open': false,
          'create': false,
          'reason': 'Немає права «Перегляд» для довідника «Працівники»',
        },
        {'refType': 'counterparty', 'open': true, 'create': false},
      ]);
      expect(access.isEmpty, isFalse);
      expect(access.canOpen('employee'), isFalse);
      expect(access.canCreate('employee'), isFalse);
      expect(access.reasonOf('employee'), contains('«Працівники»'));
      expect(access.canOpen('counterparty'), isTrue);
      expect(access.canCreate('counterparty'), isFalse);
      // A kind that is not listed opens and is created as usual.
      expect(access.canOpen('item'), isTrue);
      expect(access.canCreate(null), isTrue);
    });

    test('an answer without it restricts nothing; documents and catalog '
        'items carry it', () {
      expect(RefAccess.fromJson(null).isEmpty, isTrue);
      final doc = Document.fromJson({
        'type': 'trade.sale',
        'org': 'o',
        'date': '2026-03-15',
        'refAccess': [
          {'refType': 'counterparty', 'open': false, 'reason': 'Ні'},
        ],
      });
      expect(doc.refAccess.canOpen('counterparty'), isFalse);
      // Not a field of the document: never sent back.
      expect(doc.extra.containsKey('refAccess'), isFalse);
      expect(
        doc.copyWith(comment: 'x').refAccess.canOpen('counterparty'),
        isFalse,
      );
      final item = CatalogItem.fromJson({
        'name': 'Договір',
        'refAccess': [
          {'refType': 'counterparty', 'create': false},
        ],
      });
      expect(item.refAccess.canCreate('counterparty'), isFalse);
      expect(
        item.copyWith(name: 'x').refAccess.canCreate('counterparty'),
        isFalse,
      );
    });
  });

  test('a row `access` of the feed is a change of the roles', () {
    final change = ChangeNotification.fromJson({
      'entity': 'ACCESS',
      'id': 'roles',
      'action': 'CHANGED',
    });
    expect(change.isAccess, isTrue);
    expect(change.isDocument || change.isCatalog, isFalse);
    expect(
      ChangeNotification.fromJson({'entity': 'DOCUMENT'}).isAccess,
      isFalse,
    );
  });
}
