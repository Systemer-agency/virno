// Checks «Адміністрування → Довідкові дані»: the server's packs with their
// version, the date they were checked through and their state; the database's
// sets with their versions in the database and in the pack; «Оновити в цій
// базі» shows the changes first and applies them after the question; without a
// pack there is a warning.
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/bases/bases_api.dart';
import 'package:oblik/features/settings/settings_page/reference_data_view/reference_data_view.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/test_app.dart';
import '../../settings_fixtures.dart';
import 'reference_data_view_harness.dart';

const _location = '/settings?tab=referenceData';

JsonMap _pack() => {
  'file': 'ua-classifiers-2026.12.1.oblikdata',
  'state': ReferencePackState.ready.wire,
  'pack': 'ua-classifiers',
  'title': 'Довідкові дані: класифікатори й реквізити (Україна)',
  'version': '2026.12.1',
  'checkedThrough': '2026-12-15',
  'signedBy': 'chekchek-2026-a',
};

JsonMap _set(
  String code,
  String label, {
  String? base,
  int? rows,
  String store = '2026.12.1',
  bool pending = false,
}) => {
  'code': code,
  'label': label,
  'module': 'engine',
  'baseVersion': ?base,
  'baseRows': ?rows,
  if (base != null) 'appliedAt': '2026-12-16T09:00:00Z',
  'storeVersion': store,
  'pending': pending,
};

FakeRpc _rpc({required List<JsonMap> packs, required List<JsonMap> sets}) {
  var current = sets;
  return settingsRpc()
    ..on('referenceData.list', (_) => {'packs': packs, 'sets': current})
    ..on(
      'referenceData.diff',
      (_) => {
        'sets': [
          {
            'code': 'engine.kved',
            'label': 'КВЕД',
            'from': '2026.11.1',
            'to': '2026.12.1',
            'added': 3,
            'changed': 1,
            'closed': 2,
            'kept': 0,
            'codes': ['62.01'],
            'truncated': false,
            'warnings': <String>[],
          },
        ],
      },
    )
    ..on('referenceData.apply', (_) {
      current = [
        _set('engine.kved', 'КВЕД', base: '2026.12.1', rows: 615),
        _set(
          'engine.tax_offices',
          'Податкові інспекції',
          base: '2026.12.1',
          rows: 161,
        ),
      ];
      return {
        'sets': [
          {
            'code': 'engine.kved',
            'label': 'КВЕД',
            'from': '2026.11.1',
            'to': '2026.12.1',
            'added': 3,
            'changed': 1,
            'closed': 2,
            'kept': 0,
            'codes': ['62.01'],
            'truncated': false,
            'warnings': <String>[],
          },
        ],
      };
    });
}

Future<ReferenceDataViewHarness> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(tester, rpc, location: _location);
  return app.harness(ReferenceDataViewHarness.kind);
}

void main() {
  group('Довідкові дані', () {
    testWidgets('the pack and the sets of the base, nothing to update', (
      tester,
    ) async {
      final view = await _open(
        tester,
        _rpc(
          packs: [_pack()],
          sets: [
            _set('engine.kved', 'КВЕД', base: '2026.12.1', rows: 615),
            _set(
              'engine.tax_offices',
              'Податкові інспекції',
              base: '2026.12.1',
              rows: 161,
            ),
          ],
        ),
      );
      expect(view.packs.columns, [
        'Пакет',
        'Версія',
        'Перевірено станом на',
        'Стан',
      ]);
      expect(view.packs.textAt(0, 'Версія'), '2026.12.1');
      expect(view.packs.textAt(0, 'Перевірено станом на'), '15.12.2026');
      expect(view.packs.textAt(0, 'Стан'), 'Підписано');
      expect(view.sets.columnTexts('Набір'), ['КВЕД', 'Податкові інспекції']);
      expect(view.sets.textAt(0, 'Записів'), '615');
      expect(view.sets.textAt(1, 'Стан'), 'Актуально');
      expect(view.noPack.exists, isFalse);
      expect(view.applyButton.isEnabled, isFalse);
    });

    testWidgets('«Оновити в цій базі» shows the changes, then applies', (
      tester,
    ) async {
      final rpc = _rpc(
        packs: [_pack()],
        sets: [
          _set(
            'engine.kved',
            'КВЕД',
            base: '2026.11.1',
            rows: 612,
            pending: true,
          ),
          _set(
            'engine.tax_offices',
            'Податкові інспекції',
            base: '2026.12.1',
            rows: 161,
          ),
        ],
      );
      final view = await _open(tester, rpc);
      expect(view.sets.textAt(0, 'Стан'), 'Є новіша версія');
      await view.applyButton.tap();
      expect(rpc.count('referenceData.diff'), 1);
      expect(
        view.confirm.text,
        contains('КВЕД: 2026.11.1 → 2026.12.1; нових 3, змінено 1, закрито 2'),
      );
      expect(rpc.count('referenceData.apply'), 0);
      await view.confirm.confirmButton.tap();
      expect(rpc.count('referenceData.apply'), 1);
      expect(view.snack.message, contains('Оновлено довідкові дані: КВЕД'));
      expect(view.sets.textAt(0, 'Стан'), 'Актуально');
    });

    testWidgets('without a pack: the warning and the sets not loaded', (
      tester,
    ) async {
      final view = await _open(
        tester,
        _rpc(
          packs: const [],
          sets: [
            {
              'code': 'engine.kved',
              'label': 'КВЕД',
              'module': 'engine',
              'pending': false,
            },
          ],
        ),
      );
      expect(view.noPack.tone, StatusTone.warning);
      expect(view.noPack.message, contains('Довідкові дані не завантажено'));
      expect(view.packs.exists, isFalse);
      expect(view.sets.textAt(0, 'Стан'), 'Не завантажено');
      expect(view.sets.textAt(0, 'У базі'), '—');
    });

    testWidgets('a loaded pack asks the server for the demo companies again', (
      tester,
    ) async {
      final rpc = _rpc(packs: const [], sets: const [])
        ..onValue('infobase.template.list', const <Object>[])
        ..onValue('server.referenceData.upload', {
          'title': 'Довідкові дані',
          'version': '2026.12.1',
        });
      final app = await pumpApp(
        tester,
        rpc,
        location: _location,
        overrides: [
          referencePackPickerProvider.overrideWithValue(
            () async => (name: 'p.oblikdata', bytes: Uint8List(1)),
          ),
        ],
      );
      final view = app.harness(ReferenceDataViewHarness.kind);
      await app.container.read(demoTemplatesProvider.future);
      expect(rpc.count('infobase.template.list'), 1);
      await view.uploadButton.tap();
      expect(view.snack, showsTextContaining('2026.12.1 завантажено'));
      await app.container.read(demoTemplatesProvider.future);
      expect(rpc.count('infobase.template.list'), 2);
    });
  });
}
