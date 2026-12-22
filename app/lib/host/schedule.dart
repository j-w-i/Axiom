import 'proto.dart';

/// What the host starts at a time its person set (decision 0027). Mirrors `schedules.rs`.

/// When: by the clock of the computer the host runs on. [minute] is of the day.
sealed class When {
  const When();
  factory When.decode(Json j) => switch (j['kind']) {
    'once' => OnceAt(j['day']! as String, j['minute']! as int),
    'daily' => OnDays(j['minute']! as int, [
      for (final d in j['days'] as List<Object?>? ?? const []) d! as int,
    ]),
    'every' => EveryMinutes(j['minutes']! as int),
    _ => const UnknownWhen(),
  };
  Json encode();
}

class OnceAt extends When {
  const OnceAt(this.day, this.minute);

  /// As in `2026-12-24`.
  final String day;
  final int minute;
  @override
  Json encode() => {'kind': 'once', 'day': day, 'minute': minute};
}

class OnDays extends When {
  const OnDays(this.minute, [this.days = const []]);
  final int minute;

  /// 1 is Monday; none: every day.
  final List<int> days;
  @override
  Json encode() => {'kind': 'daily', 'minute': minute, if (days.isNotEmpty) 'days': days};
}

class EveryMinutes extends When {
  const EveryMinutes(this.minutes);
  final int minutes;
  @override
  Json encode() => {'kind': 'every', 'minutes': minutes};
}

class UnknownWhen extends When {
  const UnknownWhen();
  @override
  Json encode() => {'kind': 'unknown'};
}

/// What is to be done, and when.
class Schedule {
  const Schedule({
    required this.name,
    required this.workspace,
    required this.execution,
    required this.access,
    required this.text,
    required this.when,
    this.trust = false,
    this.apart = false,
  });
  Schedule.decode(Json j)
    : name = j['name']! as String,
      workspace = j['workspace']! as String,
      execution = Execution.decode(j['execution']! as Json),
      access = Access.values.asNameMap()[j['access']] ?? Access.unknown,
      trust = j['trust'] == true,
      apart = j['apart'] == true,
      text = j['text']! as String,
      when = When.decode(j['when']! as Json);
  final String name, workspace, text;
  final Execution execution;
  final Access access;
  final bool trust, apart;
  final When when;

  Json encode() => {
    'name': name,
    'workspace': workspace,
    'execution': execution.encode(),
    'access': access.name,
    if (trust) 'trust': true,
    if (apart) 'apart': true,
    'text': text,
    'when': when.encode(),
  };
}

enum Came { started, refused, missed, skipped, unknown }

/// One time that it came, and what came of it.
class Turn {
  const Turn(
    this.at,
    this.came, {
    int? began,
    this.session,
    this.agent,
    this.outcome,
    this.words,
    this.before = 0,
  }) : began = began ?? at;
  Turn.decode(Json j)
    : at = j['at']! as int,
      began = j['began']! as int,
      came = Came.values.asNameMap()[j['came']] ?? Came.unknown,
      session = j['session'] as String?,
      agent = j['agent'] as String?,
      outcome = j['outcome'] == null
          ? null
          : Outcome.values.asNameMap()[j['outcome']] ?? Outcome.unknown,
      words = j['words'] as String?,
      before = j['before'] as int? ?? 0;

  /// The time it was for, and when the host turned to it, in milliseconds.
  final int at, began;
  final Came came;
  final String? session, agent, words;

  /// How its run ended; null while it goes on, or waits.
  final Outcome? outcome;

  /// Times right before this one at which nothing was started either.
  final int before;
}

class ScheduleInfo {
  const ScheduleInfo(
    this.id,
    this.what, {
    this.on = true,
    this.stopped,
    this.next,
    this.past = const [],
  });
  ScheduleInfo.decode(Json j)
    : id = j['id']! as String,
      what = Schedule.decode(j),
      on = j['on'] == true,
      stopped = j['stopped'] as String?,
      next = j['next'] as int?,
      past = [for (final t in j['past'] as List<Object?>? ?? const []) Turn.decode(t! as Json)];
  final String id;
  final Schedule what;
  final bool on;

  /// Why the host turned it off itself.
  final String? stopped;
  final int? next;

  /// The last times it came, the last one first.
  final List<Turn> past;
}
