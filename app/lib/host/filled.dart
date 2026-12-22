import 'proto.dart';

/// Words from outside for the box of a new session. Nobody has sent them.
class Filled {
  const Filled(this.prompt, {this.hidden = 0});
  Filled.decode(Json j) : prompt = j['prompt']! as String, hidden = j['hidden'] as int? ?? 0;
  final String prompt;

  /// Characters that cannot be seen were in it, and the host took them out: so many.
  final int hidden;
}
