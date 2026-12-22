import 'proto.dart';

/// How a person has arranged one of their sessions (`arranged.rs`): it is set aside, or snoozed, or
/// neither; never both.
class Arranged {
  const Arranged({
    this.pinned = false,
    this.place = '',
    this.aside,
    this.why,
    this.snoozedAt,
    this.until,
    this.named = false,
  });
  Arranged.decode(Json j)
    : pinned = j['pinned'] as bool? ?? false,
      place = j['place'] as String? ?? '',
      aside = j['aside'] as int?,
      why = j['aside_why'] as String?,
      snoozedAt = j['snoozed_at'] as int?,
      until = j['snoozed_until'] as int?,
      named = j['titled_by'] == 'person';

  final bool pinned;

  /// The pinned are in the order of this text.
  final String place;

  /// Since when; and what did it, if no person.
  final int? aside;
  final String? why;

  /// Since when, and when it is back; without that, when it is woken.
  final int? snoozedAt, until;

  /// Its title is a person's own.
  final bool named;

  bool get snoozed => snoozedAt != null;

  /// Out of the way, one or the other.
  bool get away => aside != null || snoozed;
}

/// How a session was arranged before it was changed. What was there goes back as it came.
class Before {
  const Before(this.session, this.revision, this.was);
  Before.decode(Json j)
    : session = j['session']! as String,
      revision = j['revision']! as int,
      was = j['was']! as Json;
  final String session;
  final int revision;
  final Json was;

  Json encode() => {'session': session, 'revision': revision, 'was': was};

  /// Of two changes, one after the other: back to before the first.
  Before then(Before next) => Before(session, next.revision, was);
}

/// What `session.arrange` does.
abstract final class Arrange {
  static const Json pin = {'do': 'pin'}, unpin = {'do': 'unpin'};
  static const Json aside = {'do': 'aside'}, back = {'do': 'back'}, wake = {'do': 'wake'};
  static Json place(String? after) => {'do': 'place', 'after': ?after};
  static Json snooze(int? until) => {'do': 'snooze', 'until': ?until};
  static Json restore(Iterable<Before> before) => {
    'do': 'restore',
    'before': [for (final b in before) b.encode()],
  };
}
