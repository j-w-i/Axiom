/// Whether the computer is kept awake while agents work: `engine/crates/proto/src/awake.rs`.
library;

/// When its person wants that. [plugged]: only while it is not on its battery.
enum StayAwake { never, working, plugged, unknown }

/// Whether it is.
enum Held { no, yes, unavailable, unknown }

class Awake {
  const Awake(this.stay, this.held, {this.why});
  Awake.decode(Map<String, Object?> j)
    : stay = StayAwake.values.asNameMap()[j['stay']] ?? StayAwake.unknown,
      held = Held.values.asNameMap()[j['held']] ?? Held.unknown,
      why = j['why'] as String?;
  final StayAwake stay;
  final Held held;

  /// Why it cannot be done here.
  final String? why;
}
