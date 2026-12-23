import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/notification.dart';
import 'package:oblik/features/users/others_changes.dart';

void main() {
  test('the words of a change of another user by its action', () {
    String text(String action) => othersChangeText(
      ChangeNotification(
        entity: 'DOCUMENT',
        action: action,
        by: const ChangeAuthor(name: 'Анна Коваль'),
      ),
      'РН-000012',
    );
    expect(text('POSTED'), 'Анна Коваль провів(-ла) «РН-000012»');
    expect(
      text('UNPOSTED'),
      'Анна Коваль скасував(-ла) проведення «РН-000012»',
    );
    expect(
      text('DELETED'),
      'Анна Коваль позначив(-ла) на вилучення «РН-000012»',
    );
    expect(
      text('UNDELETED'),
      'Анна Коваль зняв(-ла) позначку на вилучення з «РН-000012»',
    );
    expect(text('SAVED'), 'Анна Коваль змінив(-ла) «РН-000012»');
    expect(text('EXPORTED'), 'Анна Коваль змінив(-ла) «РН-000012»');
  });
}
