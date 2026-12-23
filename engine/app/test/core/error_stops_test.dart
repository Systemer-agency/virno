// The places a failed save leads to, one by one (`ErrorStops`, F8 / Shift+F8):
// the fields and the cells that show their messages, in the order of the form;
// then the banner if it lists a message no field shows; then the places the
// form still has for such messages.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/validation/error_stops.dart';
import 'package:oblik/core/validation/validation_errors.dart';

ValidationErrors _errors(List<JsonMap> messages) => ValidationErrors.of(
  RpcException(
    code: 1001,
    message: 'Перевірте заповнення полів',
    data: {'kind': 'VALIDATION', 'messages': messages},
  ),
  form: ValidationForm.document,
);

JsonMap _m(String field, String message) => {
  'field': field,
  'message': message,
};

const _order = FormOrder(
  fields: ['number', 'date', 'counterparty', 'contract', 'comment'],
  tables: {
    'goods': ['item', 'qty', 'price'],
    'services': ['service', 'amount'],
  },
);

void main() {
  test('the fields in the order of the form, then the rows of the tables '
      'row by row, column by column — whatever the order of the server', () {
    final errors = _errors([
      _m('goods[1].qty', 'Кількість'),
      _m('contract', 'Не заповнено поле «Договір»'),
      _m('goods[0].price', 'Ціна'),
      _m('counterparty', 'Не заповнено поле «Покупець»'),
      _m('goods[0].item', 'Номенклатура'),
    ]);
    final stops = ErrorStops.of(errors, _order);
    expect(stops.stops, const [
      FieldStop('counterparty'),
      FieldStop('contract'),
      CellStop('goods', row: 0, column: 'item'),
      CellStop('goods', row: 0, column: 'price'),
      CellStop('goods', row: 1, column: 'qty'),
    ]);
    expect(stops.count, 5);
    expect(stops.first, const FieldStop('counterparty'));
  });

  test('a place with two messages is one stop; the counter counts the '
      'messages, one text at one place once', () {
    final errors = _errors([
      _m('counterparty', 'Не заповнено поле «Покупець»'),
      _m('counterparty', 'Контрагент позначений на вилучення'),
      _m('counterparty', 'Контрагент позначений на вилучення'),
    ]);
    final stops = ErrorStops.of(errors, _order);
    expect(stops.stops, const [FieldStop('counterparty')]);
    expect(stops.count, 2);
  });

  test('an error without field messages (a refusal, a rule of the whole '
      'document) is the banner alone', () {
    final stops = ErrorStops.of(ValidationErrors.none, _order);
    expect(stops.stops, const [BannerStop()]);
    expect(stops.count, 0);
  });

  test('a general message and a field the form does not show go to the '
      'banner, after the places of the fields', () {
    final errors = _errors([
      _m('', 'Період закрито'),
      _m('currencyRate', 'Курс не задано'),
      _m('date', 'Дата поза періодом'),
    ]);
    expect(ErrorStops.of(errors, _order).stops, const [
      FieldStop('date'),
      BannerStop(),
    ]);
  });

  test('a rule of a whole table part («Додайте хоча б один товар»): the '
      'banner says it first, the next step is the table itself', () {
    final errors = _errors([_m('goods', 'Додайте хоча б один товар')]);
    expect(ErrorStops.of(errors, _order).stops, const [
      BannerStop(),
      CellStop('goods'),
    ]);
  });

  test('an error of a whole row leads to its first column; a column the '
      'table has not — to the row, and the banner says it', () {
    final row = _errors([_m('goods[2]', 'Рядок порожній')]);
    expect(ErrorStops.of(row, _order).stops, const [CellStop('goods', row: 2)]);
    final column = _errors([_m('goods[0].vatRate', 'Ставка')]);
    expect(ErrorStops.of(column, _order).stops, const [
      BannerStop(),
      CellStop('goods', row: 0),
    ]);
  });

  test('a message no cell of a matrix shows goes to the banner only', () {
    final errors = _errors([
      _m('counterparty', 'Покупець'),
      _m('goods[5].qty', 'Рядок без клітинки'),
    ]);
    final hidden = errors.all.where((e) => e.table == 'goods');
    expect(ErrorStops.of(errors, _order, unshown: hidden).stops, const [
      FieldStop('counterparty'),
      BannerStop(),
    ]);
  });

  test('a step goes round the end both ways and starts from the first', () {
    final stops = ErrorStops.of(
      _errors([_m('date', 'a'), _m('counterparty', 'b'), _m('', 'c')]),
      _order,
    );
    expect(stops.length, 3);
    expect(stops.step(null), 0);
    expect(stops.step(0), 1);
    expect(stops.step(2), 0);
    expect(stops.step(0, forward: false), 2);
    expect(stops.step(null, forward: false), 2);
    // The errors changed under the cursor: from the first again.
    expect(stops.step(7), 0);
  });

  test('inOrder keeps the order of the server for one place', () {
    final errors = _errors([
      _m('goods[0].qty', 'перше'),
      _m('goods[0].qty', 'друге'),
      _m('date', 'дата'),
    ]);
    expect(
      [for (final e in errors.inOrder(_order)) e.message],
      ['дата', 'перше', 'друге'],
    );
  });
}
