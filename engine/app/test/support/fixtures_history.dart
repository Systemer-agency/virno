// Fixtures of versions, diffs and the change journal.
import 'package:oblik/core/json.dart';

import 'fixtures.dart';
import 'fixtures_auth.dart';

/// Versions of the invoice (current version 3): Анна saved, Олег saved
/// (price 600 → 650, a row added), Олег posted, the closing re-posted
/// without changes (version 4 is a hidden «same_as» re-posting when the
/// form holds version 4).
final historyVersionsJson = <JsonMap>[
  {
    'version': 1,
    'action': 'SAVE',
    'actionLabel': 'Записано',
    'status': 'DRAFT',
    'changedAt': '2026-03-15T09:00:00Z',
    'user': {'id': annaId, 'name': 'Анна Коваль'},
  },
  {
    'version': 2,
    'action': 'SAVE',
    'actionLabel': 'Записано',
    'status': 'DRAFT',
    'changedAt': '2026-03-15T09:10:00Z',
    'user': {'id': olegId, 'name': 'Олег Петренко'},
    'summary': {
      'fields': ['Ціна'],
      'tables': {
        'goods': {'added': 1, 'removed': 0, 'changed': 1},
      },
    },
  },
  {
    'version': 3,
    'action': 'POST',
    'actionLabel': 'Проведено',
    'status': 'POSTED',
    'changedAt': '2026-03-15T09:20:00Z',
    'user': {'id': olegId, 'name': 'Олег Петренко'},
  },
  {
    'version': 4,
    'action': 'POST',
    'actionLabel': 'Перепроведено (без змін)',
    'status': 'POSTED',
    'changedAt': '2026-03-31T18:00:00Z',
    'user': {'id': systemUserId, 'name': 'Система'},
    'contentChanged': false,
  },
];

/// `doc.version.diff {from: 1, to: 2}` of the invoice.
JsonMap docDiffJson({bool unchanged = false}) => {
  'entity': 'DOCUMENT',
  'id': invoiceId,
  'type': 'trade.sales_invoice',
  'from': {
    'version': 1,
    'user': {'id': annaId, 'name': 'Анна Коваль'},
    'changedAt': '2026-03-15T09:00:00Z',
    'action': 'SAVE',
  },
  'to': {
    'version': 2,
    'user': {'id': olegId, 'name': 'Олег Петренко'},
    'changedAt': '2026-03-15T09:10:00Z',
    'action': 'SAVE',
  },
  'status': null,
  'deletionMark': null,
  'fields': unchanged
      ? <JsonMap>[]
      : [
          {
            'path': 'header.counterparty',
            'label': 'Контрагент',
            'before': alphaId,
            'after': betaId,
            'beforeText': 'ТОВ «Альфа»',
            'afterText': 'ТОВ «Бета»',
          },
        ],
  'tables': unchanged
      ? <JsonMap>[]
      : [
          {
            'table': 'goods',
            'label': 'Товари',
            'rows': [
              {
                'change': 'changed',
                'before': 1,
                'after': 1,
                'fields': [
                  {
                    'path': 'price',
                    'label': 'Ціна',
                    'before': '600.0000',
                    'after': '650.0000',
                    'beforeText': '600,00',
                    'afterText': '650,00',
                  },
                ],
              },
              {
                'change': 'added',
                'after': 2,
                'values': [
                  {'label': 'Номенклатура', 'text': 'Стіл письмовий'},
                  {'label': 'Кількість', 'text': '1,000'},
                ],
              },
              {
                'change': 'removed',
                'before': 2,
                'values': [
                  {'label': 'Номенклатура', 'text': 'Кава'},
                ],
              },
            ],
          },
        ],
  'totals': unchanged
      ? <JsonMap>[]
      : [
          {
            'path': 'totals.total',
            'label': 'Разом',
            'beforeText': '1 440,00',
            'afterText': '2 220,00',
            'computed': true,
          },
        ],
  'unchanged': unchanged,
};

/// The 1005 data of the invoice: Анна changed it to version 4 while the form
/// holds version 3.
final conflictData = <String, Object?>{
  'kind': 'CONFLICT',
  'entity': 'DOCUMENT',
  'id': invoiceId,
  'currentVersion': 4,
  'yourVersion': 3,
  'changedBy': {'id': annaId, 'name': 'Анна Коваль'},
  'changedAt': '2026-03-20T08:42:11.120Z',
  'action': 'POST',
};

/// A page of `audit.operation.list`.
JsonMap auditPageJson({int? next, int firstId = 812}) => {
  'items': [
    {
      'id': firstId,
      'at': '2026-03-15T09:20:00Z',
      'user': {'id': olegId, 'name': 'Олег Петренко'},
      'kind': 'DOCUMENT',
      'kindLabel': 'Документи',
      'method': 'doc.save',
      'title':
          'Проведено «Реалізація товарів і послуг РН-000012 від 15.03.2026»',
      'org': {'id': orgId, 'name': 'ТОВ «Приклад Трейд»'},
      'client': '192.168.1.15',
      'objects': 1,
      'entries': [
        {
          'id': 3001,
          'action': 'POST',
          'actionLabel': 'Проведено',
          'entity': 'DOCUMENT',
          'entityId': invoiceId,
          'objectType': 'trade.sales_invoice',
          'objectTypeLabel': 'Реалізація товарів і послуг',
          'label': 'Реалізація товарів і послуг РН-000012 від 15.03.2026',
          'version': 3,
          'summary': {
            'fields': 1,
            'tables': {
              'goods': {'added': 0, 'removed': 0, 'changed': 1},
            },
          },
        },
      ],
      'moreEntries': 0,
    },
    {
      'id': firstId - 1,
      'at': '2026-03-14T16:05:00Z',
      'user': {'id': annaId, 'name': 'Анна Коваль'},
      'kind': 'settings',
      'kindLabel': 'Налаштування обліку',
      'method': 'policy.set',
      'title': 'Змінено облікову політику',
      'client': 'local',
      'objects': 1,
      'entries': [
        {
          'id': 3000,
          'action': 'SET_POLICY',
          'actionLabel': 'Змінено облікову політику',
          'entity': 'ORGANIZATION',
          'entityId': orgId,
          'label': 'ТОВ «Приклад Трейд»',
          'summary': {
            'before': {'inventoryCosting': 'fifo'},
            'after': {'inventoryCosting': 'average'},
          },
        },
      ],
      'moreEntries': 0,
    },
  ],
  'nextCursor': ?next,
};
