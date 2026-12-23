import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/org_profile.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/features/regforms/regforms_models.dart';

// The server decides whether an organization files a form and which tab the
// form is on (`regforms.form.list {org, year}`: `visible`, `hiddenReason`,
// `area`, `areaLabel`, `payerKind`). A server test checks those rules.

void main() {
  test('the model reads the decision of the server', () {
    final f = RegForm.fromJson({
      'code': 'J0200126',
      'title': 'Податкова декларація з податку на додану вартість',
      'module': 'vat',
      'moduleLabel': 'ПДВ',
      'visible': false,
      'hiddenReason': 'Організація не є платником ПДВ (ст. 180, 183 ПКУ)',
      'area': 'vat',
      'areaLabel': 'ПДВ',
      'payerKind': 'LEGAL',
    });
    expect(f.visible, isFalse);
    expect(f.hiddenReason, 'Організація не є платником ПДВ (ст. 180, 183 ПКУ)');
    expect(f.area, 'vat');
    expect(f.areaLabel, 'ПДВ');
    expect(f.payerKind, RegformPayerKind.legal);
  });

  test('the periods the organization files are the server\'s: a ФОП with '
      'the quarterly VAT period files F0200126 for the quarters only '
      '(п. 202.3 ПКУ)', () {
    Map<String, Object?> json({List<String>? filed}) => {
      'code': 'F0200126',
      'title': 'Податкова декларація з податку на додану вартість',
      'module': 'vat',
      'periodKinds': ['MONTH', 'QUARTER'],
      'filedPeriods': ?filed,
    };
    final quarterly = RegForm.fromJson(
      json(filed: ['2027-Q1', '2027-Q2', '2027-Q3', '2027-Q4']),
    );
    expect(
      [for (final p in quarterly.periodsOf(2027)) p.wire],
      ['2027-Q1', '2027-Q2', '2027-Q3', '2027-Q4'],
    );
    // Without the decision (no organization asked), the form has every period
    // of its kinds: 12 months and 4 quarters.
    expect(RegForm.fromJson(json()).periodsOf(2027), hasLength(16));
  });

  test('without the decision (a list asked without an organization) the form '
      'is visible on the tab of its module', () {
    final f = RegForm.fromJson({
      'code': 'J0602008',
      'title': 'Декларація з плати за землю',
      'module': 'localtax',
      'moduleLabel': 'Місцеві податки',
    });
    expect(f.visible, isTrue);
    expect(f.hiddenReason, isNull);
    expect(f.area, 'localtax');
    expect(f.areaLabel, 'Місцеві податки');
    expect(f.payerKind, isNull);
  });

  test('the menu «XML для ДПС» of a document offers the form of the kind of '
      'payer: J… to a company, F… to a ФОП', () {
    RegForm form(String code, RegformPayerKind? kind) =>
        RegForm(code: code, title: code, module: 'vat', payerKind: kind);
    const company = OrgProfile();
    const fop = OrgProfile(kind: OrgKind.fop);
    expect(
      form('J1201016', RegformPayerKind.legal).fitsPayerOf(company),
      isTrue,
    );
    expect(form('J1201016', RegformPayerKind.legal).fitsPayerOf(fop), isFalse);
    expect(form('F1201016', RegformPayerKind.fop).fitsPayerOf(fop), isTrue);
    expect(
      form('F1201016', RegformPayerKind.fop).fitsPayerOf(company),
      isFalse,
    );
    expect(form('J0602008', null).fitsPayerOf(fop), isTrue);
  });

  test('the label of a tab: the one the server gave its forms, else the name '
      'of the module of that code, else the code', () {
    final forms = [
      RegForm(
        code: 'S0301016',
        title: '1-ПВ',
        module: 'payroll',
        moduleLabel: 'Зарплата і кадри',
        area: 'derzhstat',
        areaLabel: 'Держстат',
      ),
    ];
    expect(regAreaLabel('derzhstat', forms), 'Держстат');
    expect(regAreaLabel('payroll', forms), 'Зарплата і кадри');
    expect(regAreaLabel('closing', forms), 'closing');
    expect(regAreaLabel(''), 'Інші');
  });

  test('the recipient of a form: Держстат for S…, ДПС for the rest', () {
    expect(regRecipient('S0301016'), 'Держстат');
    expect(regRecipientOf('S0220104'), 'Держстату');
    expect(regRecipient('J0200126'), 'ДПС');
    expect(regAcceptedLabel('S0500913', accepted: true), 'прийнято Держстатом');
    expect(regAcceptedLabel('J0500111', accepted: false), 'не прийнято ДПС');
  });
}
