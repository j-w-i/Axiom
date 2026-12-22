part of 'proto.dart';

/// What an agent's program does with words that reach it while it works.
enum Hears {
  now,

  /// One thing at a time: it is told them after its turn.
  after,

  /// It takes them, and decides itself when it hears them.
  decides,
  unknown,
}

/// Something said to an agent waits to be heard by it.
class PromptWaits extends Body {
  const PromptWaits(this.agent, this.item, {this.after = false});
  factory PromptWaits._decode(Json j) =>
      PromptWaits(j['agent']! as String, j['item']! as String, after: j['after'] as bool? ?? false);
  final String agent, item;

  /// Until the turn it is in is over.
  final bool after;
}

/// It is told these now.
class PromptHeard extends Body {
  const PromptHeard(this.agent, this.items);
  factory PromptHeard._decode(Json j) =>
      PromptHeard(j['agent']! as String, [for (final i in j['items']! as List) i as String]);
  final String agent;
  final List<String> items;
}

/// A person has taken it back, and the agent has heard nothing of it.
class PromptTaken extends Body {
  const PromptTaken(this.agent, this.item);
  factory PromptTaken._decode(Json j) => PromptTaken(j['agent']! as String, j['item']! as String);
  final String agent, item;
}

/// What an agent's program does with what is said while it works, as it has said itself.
class AgentHears extends Body {
  const AgentHears(this.agent, this.how);
  factory AgentHears._decode(Json j) =>
      AgentHears(j['agent']! as String, _enum(Hears.values, j['how'], Hears.unknown));
  final String agent;
  final Hears how;
}
