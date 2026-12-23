import '../../core/modules/client_module.dart';
import 'regforms_contributions.dart';

/// The client part of the platform crate `regforms`, in `regforms/`: only its
/// additions to the slots of the generic screens. Every build has the regulated
/// forms, so their pages stay in the router; only `lib/modules.dart` lists it.
final regformsModule = ClientModule(
  'regforms',
  label: 'Регламентована звітність',
  contributes: regformsContributions,
);
