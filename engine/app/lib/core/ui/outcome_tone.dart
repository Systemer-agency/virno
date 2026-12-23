import '../models/meta.dart';
import 'ds/tokens/ds_tone.dart';

/// The tone of a status that is a value of a model enum with a meaning
/// (`EnumValue.outcome`): the only mapping «what the status means → its
/// colour».
StatusTone toneOfOutcome(ValueOutcome outcome) => switch (outcome) {
  ValueOutcome.done => StatusTone.success,
  ValueOutcome.attention => StatusTone.warning,
  ValueOutcome.failed => StatusTone.error,
  ValueOutcome.pending => StatusTone.pending,
  ValueOutcome.neutral => StatusTone.neutral,
};
