import '../transcript/safe_text.dart';
import 'proto.dart';

/// An entry of the host's record: what was done with authority in a session, by whom, and what let
/// it through (SI-23).
class Deed {
  const Deed(
    this.seq,
    this.at,
    this.chain,
    this.tool,
    this.subject, {
    this.answered = false,
    this.rules = const [],
    this.asked = true,
    this.containment = '',
  });
  Deed.decode(Json j)
    : seq = j['seq']! as int,
      at = j['at']! as int,
      chain = [for (final a in j['chain'] as List<Object?>? ?? const []) a! as String],
      tool = j['tool']! as String,
      subject = j['subject']! as String,
      answered = j['answered'] != null,
      rules = [for (final r in j['rules'] as List<Object?>? ?? const []) r! as String],
      asked = j['decision'] == 'ask',
      containment = j['containment'] as String? ?? '';
  final int seq, at;

  /// Who did it, from the session's own agent down. None: its person.
  final List<String> chain, rules;
  final String tool, subject, containment;

  /// A person answered a question about exactly this; or one was due.
  final bool answered, asked;

  /// What let it through, as far as it is on record.
  String get why => rules.contains('a person')
      ? 'Your own act'
      : answered
      ? 'You allowed it'
      : asked
      ? 'You allowed the same before, for the session'
      : rules.isEmpty
      ? 'Its access allows it'
      : 'Allowed by ${rules.map((r) => oneLine(visible(r), 80)).join(', ')}';

  /// What held it back while it ran.
  String? get held => switch (containment) {
    'axiom' => 'in Axiom\'s sandbox',
    'harness' => 'held back by the program\'s own sandbox',
    'none' when chain.isNotEmpty => 'not held back by a sandbox',
    _ => null,
  };
}
