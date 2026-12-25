import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/print/print_actions.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_hr.dart';
import '../../../support/test_app.dart';
import 'personal_file_page_harness.dart';

class _Opener implements PdfOpener {
  final opened = <PrintTarget>[];

  @override
  Future<String> open(PrintTarget target) async {
    opened.add(target);
    return 'Відкрито';
  }
}

Document pushedDocument(TestApp app) {
  final top = app.router.routerDelegate.currentConfiguration.last;
  return (top as ImperativeRouteMatch).matches.extra! as Document;
}

/// Why a role without «Зміна» on persons cannot change their card.
const _noEdit =
    'Немає права «Зміна» для довідника «Фізична особа». Ваші ролі: '
    'Керівник. Зверніться до адміністратора бази.';

/// Why a role without «Створення» of vacations cannot enter one.
const _noVacation =
    'Немає права «Створення» для документів «Відпустка». Ваші ролі: '
    'Керівник. Зверніться до адміністратора бази.';

/// [hrRpc] for a view-only role: the `person` and `hr.vacation` lists report
/// that «Записати» / «Створити» are not allowed for it.
FakeRpc _viewOnlyRpc() {
  final rpc = hrRpc();
  final catalogs = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) async {
    final answer = await catalogs(p);
    if (p['type'] != 'person') return answer;
    return {
      ...asJsonMap(answer),
      'availableActions': [
        {'id': 'edit', 'enabled': false, 'reason': _noEdit},
      ],
    };
  });
  final docs = rpc.handlerOf('doc.list')!;
  rpc.on('doc.list', (p) async {
    final answer = await docs(p);
    if (!asJsonList(p['types'] ?? const <Object?>[]).contains('hr.vacation')) {
      return answer;
    }
    return {
      ...asJsonMap(answer),
      'availableActions': [
        {'id': 'create', 'enabled': false, 'reason': _noVacation},
      ],
    };
  });
  return rpc;
}

void main() {
  testWidgets('without «Створення» of vacations «Оформити відпустку» is '
      'disabled with the reason', (tester) async {
    final rpc = _viewOnlyRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/personal-file?employee=$hrEmp1',
    );
    final file = app.harness(PersonalFilePageHarness.kind);
    await file.showTab('vacations');
    expect(file.newVacationButton.isEnabled, isFalse);
    expect(file.newVacationButton.tooltip, contains(_noVacation));
    expect(rpc.calls.where((c) => c.method == 'doc.new'), isEmpty);
  });

  testWidgets('without «Зміна» of the person «Додати зміну», Enter and Del '
      'of «Військовий облік» say the reason and save nothing', (tester) async {
    final rpc = _viewOnlyRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/personal-file?employee=$hrEmp1',
    );
    final file = app.harness(PersonalFilePageHarness.kind);
    await file.showTab('military');
    expect(file.addRowButton('military').isEnabled, isFalse);
    expect(file.addRowButton('military').tooltip, contains(_noEdit));
    final table = file.personTable('military');
    await table.insert();
    expect(file.rowDialog('military'), isNotShown);
    expect(app.screen, showsText(_noEdit));
    await table.select(0);
    await table.openSelected();
    expect(file.rowDialog('military'), isNotShown);
    await table.keys.deleteRow();
    expect(rpc.calls.where((c) => c.method == 'catalog.save'), isEmpty);
  });

  testWidgets('the file of an employee comes from hr.personalCard.get', (
    tester,
  ) async {
    final rpc = hrRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/personal-file?employee=$hrEmp1',
    );
    final file = app.harness(PersonalFilePageHarness.kind);

    expect(rpc.lastParams('hr.personalCard.get'), {
      'org': orgId,
      'employee': hrEmp1,
      'date': '2026-03-20',
    });
    expect(file.title, 'Особова справа: Коваленко Ірина Петрівна');
    expect(app.screen, showsText('Особова справа: Коваленко Ірина Петрівна'));
    // «Загальне» shows the employee, the terms on the date and the person.
    expect(app.screen, showsText('Основне місце роботи'));
    expect(app.screen, showsText('Бухгалтерія'));
    expect(app.screen, showsText('12.04.1990'));

    // Only the employees who work on the date; «Усі» adds the dismissed.
    expect(file.employees, hidesText('Звільнений Петро Петрович'));
    await file.workingFilter.select('Усі');
    expect(file.employees, showsText('Звільнений Петро Петрович'));

    // Another employee: the card of that one.
    await file.selectEmployee('Шевчук Олег Іванович');
    expect(rpc.lastParams('hr.personalCard.get')['employee'], hrEmp2);
  });

  testWidgets('tabs: history, vacations with «Оформити відпустку», time', (
    tester,
  ) async {
    final rpc = hrRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/personal-file?employee=$hrEmp1',
    );
    final file = app.harness(PersonalFilePageHarness.kind);
    await file.showTab('history');
    expect(app.screen, showsText('ПР-000001'));
    expect(app.screen, showsText('Прийняття'));

    await file.showTab('time');
    expect(app.screen, showsText('Відсутності за 2026 рік'));
    expect(app.screen, showsText('ВД-000001'));
    expect(app.screen, showsText('14'), reason: '02–15.02 = 14 days');

    await file.showTab('vacations');
    expect(app.screen, showsText('Щорічна основна: залишок 13 дн.'));
    await file.newVacationButton.tap();
    expect(rpc.lastParams('doc.new')['type'], 'hr.vacation');
    // The employee goes through the server (`doc.recalculate`) before reaching
    // the form.
    final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    expect(asJsonMap(sent['header'])['employee'], hrEmp1);
    expect(app.location, '/documents/new/hr.vacation');
    final doc = pushedDocument(app);
    expect(doc.header['employee'], hrEmp1);
    expect(doc.header[r'employee$'], 'Коваленко Ірина Петрівна');
  });

  testWidgets('«Військовий облік»: «Додати зміну» saves the person', (
    tester,
  ) async {
    final rpc = hrRpc()
      ..on(
        'catalog.get',
        (p) => {
          'id': hrPerson1,
          'code': '',
          'name': 'Коваленко Ірина Петрівна',
          'version': 3,
          'data': {
            'birthDate': '1990-04-12',
            'military': asJsonMap(personalCard()['person'])['military'],
          },
        },
      )
      ..on('catalog.save', (p) => asJsonMap(p['item']));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/personal-file?employee=$hrEmp1',
    );
    final file = app.harness(PersonalFilePageHarness.kind);
    await file.showTab('military');
    expect(
      app.screen,
      showsText("На 20.03.2026: Військовозобов'язаний, солдат, ВОС 100500"),
    );
    expect(app.screen, showsText('Печерський РТЦК та СП'));

    await file.addRowButton('military').tap();
    final dialog = file.rowDialog('military');
    expect(dialog, isShown);
    // The latest record with the file date.
    expect(dialog.field('from'), showsText('20.03.2026'));
    await dialog.field('rank').enterText('старший солдат');
    await dialog.keys.submit();

    final saved = asJsonMap(rpc.lastParams('catalog.save')['item']);
    expect(rpc.lastParams('catalog.save')['type'], 'person');
    final rows = asJsonList(asJsonMap(saved['data'])['military']);
    expect(rows, hasLength(2));
    expect(asJsonMap(rows.last)['from'], '2026-03-20');
    expect(asJsonMap(rows.last)['rank'], 'старший солдат');
    expect(asJsonMap(rows.last)['vos'], '100500');
    expect(asJsonMap(saved['data'])['birthDate'], '1990-04-12');
  });

  testWidgets('«Військовий облік»: Del removes the row after the question', (
    tester,
  ) async {
    final rpc = hrRpc()
      ..on(
        'catalog.get',
        (p) => {
          'id': hrPerson1,
          'code': '',
          'name': 'Коваленко Ірина Петрівна',
          'version': 3,
          'data': {
            'birthDate': '1990-04-12',
            'military': asJsonMap(personalCard()['person'])['military'],
          },
        },
      )
      ..on('catalog.save', (p) => asJsonMap(p['item']));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/personal-file?employee=$hrEmp1',
    );
    final file = app.harness(PersonalFilePageHarness.kind);
    await file.showTab('military');
    final table = file.personTable('military');
    await table.select(0);
    await table.keys.deleteRow();
    final confirm = app.screen.confirmDialog;
    expect(confirm.title, 'Видалити рядок?');
    await confirm.confirm();

    final saved = asJsonMap(rpc.lastParams('catalog.save')['item']);
    expect(asJsonList(asJsonMap(saved['data'])['military']), isEmpty);
  });

  testWidgets('«Друк» prints П-2 through the report hr_personal_card', (
    tester,
  ) async {
    final rpc = hrRpc();
    final opener = _Opener();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/personal-file?employee=$hrEmp1&tab=print',
      overrides: [pdfOpenerProvider.overrideWithValue(opener)],
    );
    await app.harness(PersonalFilePageHarness.kind).printP2Button.tap();
    final t = opener.opened.single as ReportPrint;
    expect(t.code, 'hr.personal_card');
    expect(t.form, 'hr.personal_card');
    expect(t.params, {'org': orgId, 'employee': hrEmp1, 'date': '2026-03-20'});
    await tester.pump(const Duration(seconds: 10));
  });

  testWidgets('on a phone the list of the employees stands above the file, '
      'the refresh tip loses its key for a finger', (tester) async {
    final app = await pumpApp(
      tester,
      hrRpc(),
      location: '/hr/personal-file?employee=$hrEmp1',
      window: WindowSize.phone,
    );
    final file = app.harness(PersonalFilePageHarness.kind);
    final list = file.employees.rect;
    final tab = file.tab('general').rect;
    expect(list.bottom, lessThanOrEqualTo(tab.top));
    expect(list.width, greaterThan(tab.width / 2));
    final refresh = file.refreshButton;
    expect(refresh.tooltip, 'Оновити (Ctrl+Shift+F5)');
    await file.tab('general').touch();
    expect(refresh.tooltip, 'Оновити');
  });

  testWidgets('on a wide window the list stands beside the file', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      hrRpc(),
      location: '/hr/personal-file?employee=$hrEmp1',
    );
    final file = app.harness(PersonalFilePageHarness.kind);
    expect(
      file.employees.rect.right,
      lessThanOrEqualTo(file.tab('general').rect.left),
    );
  });

  // «На дату» is a field with a label on its frame: it does not fit the height
  // of the tab strip, and at its end it takes the room of the tabs.
  testWidgets('on a phone «На дату» stands above the tabs and keeps working', (
    tester,
  ) async {
    final rpc = hrRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/personal-file?employee=$hrEmp1',
      window: WindowSize.phone,
    );
    final file = app.harness(PersonalFilePageHarness.kind);
    final date = file.dateField.rect;
    final general = file.tab('general').rect;
    expect(date.bottom, lessThanOrEqualTo(general.top));
    // The strip keeps its width for the tabs: «Загальне» and «Кадрова
    // історія» side by side.
    expect(file.tab('history').rect.left, greaterThan(general.left));
    expect(
      file.tab('history').rect.top,
      moreOrLessEquals(general.top, epsilon: 1),
    );
    await file.dateField.commitText('01.02.2026');
    expect(rpc.lastParams('hr.personalCard.get')['date'], '2026-02-01');
  });

  for (final window in [WindowSize.tablet, const Size(1280, 700)]) {
    testWidgets('on ${window.width.toInt()} px «На дату» stands whole above '
        'the tabs', (tester) async {
      final app = await pumpApp(
        tester,
        hrRpc(),
        location: '/hr/personal-file?employee=$hrEmp1',
        window: window,
      );
      final file = app.harness(PersonalFilePageHarness.kind);
      final date = file.dateField.rect;
      final general = file.tab('general').rect;
      expect(date.height, greaterThanOrEqualTo(DsSize.control));
      expect(date.bottom, lessThanOrEqualTo(general.top));
      expect(date.left, greaterThan(file.employees.rect.right));
    });
  }
}
