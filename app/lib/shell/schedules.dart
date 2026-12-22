import 'dart:async';

import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../host/schedule.dart';
import '../patterns/model_name.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/overlay.dart';
import '../ui/press.dart';
import '../ui/status.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'start.dart';

/// What starts at a time (decision 0027): the list of it, and one of it as it is set.

const _days = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
const _wholeDays = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];
const _months = [
  'Jan',
  'Feb',
  'Mar',
  'Apr',
  'May',
  'Jun',
  'Jul',
  'Aug',
  'Sep',
  'Oct',
  'Nov',
  'Dec',
];

String _two(int n) => '$n'.padLeft(2, '0');
String clockWords(int minute) => '${_two(minute ~/ 60)}:${_two(minute % 60)}';

/// `2026-12-24`, as the host has a day.
String dayKey(DateTime d) => '${'${d.year}'.padLeft(4, '0')}-${_two(d.month)}-${_two(d.day)}';

/// Which day it is, as one says it.
String dayWords(DateTime at, DateTime now) {
  // By the calendar: a day may have 23 hours.
  final apart = DateTime.utc(
    at.year,
    at.month,
    at.day,
  ).difference(DateTime.utc(now.year, now.month, now.day)).inDays;
  return switch (apart) {
    0 => 'today',
    1 => 'tomorrow',
    -1 => 'yesterday',
    _ =>
      '${_days[at.weekday - 1]} ${at.day} ${_months[at.month - 1]}'
          '${at.year == now.year ? '' : ' ${at.year}'}',
  };
}

String momentWords(int at, DateTime now) {
  final d = DateTime.fromMillisecondsSinceEpoch(at);
  return '${dayWords(d, now)} at ${_two(d.hour)}:${_two(d.minute)}';
}

/// So many minutes, in the largest whole unit.
String spanWords(int minutes) {
  String n(int n, String unit) => n == 1 ? '1 $unit' : '$n ${unit}s';
  return minutes >= 1440 && minutes % 1440 == 0
      ? n(minutes ~/ 1440, 'day')
      : minutes >= 60 && minutes % 60 == 0
      ? n(minutes ~/ 60, 'hour')
      : n(minutes, 'minute');
}

String whenWords(When w, DateTime now) => switch (w) {
  OnceAt(:final day, :final minute) => switch (DateTime.tryParse(day)) {
    final d? => 'Once, ${dayWords(d, now)} at ${clockWords(minute)}',
    null => 'Once',
  },
  OnDays(:final minute, :final days) =>
    '${switch (days) {
      [] => 'Every day',
      [1, 2, 3, 4, 5] => 'Weekdays',
      [6, 7] => 'Weekends',
      _ => days.where((d) => d >= 1 && d <= 7).map((d) => _days[d - 1]).join(', '),
    }} at ${clockWords(minute)}',
  EveryMinutes(:final minutes) => 'Every ${spanWords(minutes).replaceFirst(RegExp('^1 '), '')}',
  UnknownWhen() => 'At a time this version does not know',
};

/// Whether it was for a single time, and that has passed.
bool isOver(ScheduleInfo k, DateTime now) {
  if (k.on) return false;
  final w = k.what.when;
  final d = w is OnceAt ? DateTime.tryParse(w.day) : null;
  return d != null && !DateTime(d.year, d.month, d.day, 0, (w as OnceAt).minute).isAfter(now);
}

/// What came of one time that it was due. [asks]: what it began waits for its person.
(AgentState, String) turnWords(Turn t, DateTime now, {required bool asks}) {
  final at = momentWords(t.at, now);
  final why = t.words == null ? '' : ': ${oneLine(visible(t.words!), 160)}';
  final (state, words) = switch (t) {
    Turn(came: Came.started, outcome: null) when asks => (
      AgentState.asking,
      'Waits for you since $at',
    ),
    Turn(came: Came.started, outcome: null) => (AgentState.running, 'At work since $at'),
    Turn(outcome: Outcome.completed) => (AgentState.done, 'Finished, begun $at'),
    Turn(outcome: Outcome.failed) => (AgentState.failed, 'Failed, begun $at$why'),
    Turn(outcome: Outcome.cancelled) => (AgentState.waiting, 'Stopped, begun $at'),
    Turn(outcome: Outcome.interrupted) => (
      AgentState.failed,
      'Cut short when the host stopped, begun $at',
    ),
    Turn(came: Came.refused) => (AgentState.failed, 'Could not start $at$why'),
    Turn(came: Came.missed) => (
      AgentState.waiting,
      'Missed $at: Axiom was not running, or the computer slept',
    ),
    Turn(came: Came.skipped) => (AgentState.waiting, 'Skipped $at: the one before was not done'),
    _ => (AgentState.waiting, 'Came $at'),
  };
  final late = (t.began - t.at) ~/ 60000;
  return (
    state,
    [
      words,
      if (t.came == Came.started && late >= 5)
        '${spanWords(late >= 60 ? late ~/ 60 * 60 : late)} late',
      if (t.before > 0) '${t.before} before it ${t.came == Came.skipped ? 'too' : 'missed'}',
    ].join(', '),
  );
}

const _access = {
  Access.read: 'Read only',
  Access.ask: 'Ask first',
  Access.work: 'Work without asking',
};

/// All that starts at a time, and what came of it.
class SchedulesPage extends StatefulWidget {
  const SchedulesPage(
    this.store, {
    required this.onNew,
    required this.onEdit,
    required this.onOpen,
    super.key,
    this.now = DateTime.now,
  });
  final HostStore store;
  final VoidCallback onNew;
  final ValueChanged<ScheduleInfo> onEdit;

  /// Shows a session one of them began.
  final ValueChanged<String> onOpen;
  final DateTime Function() now;
  @override
  State<SchedulesPage> createState() => _SchedulesPageState();
}

enum _Do { run, edit, remove }

class _SchedulesPageState extends State<SchedulesPage> {
  String? _problem, _leaving;
  final _busy = <String>{}, _open = <String>{};

  @override
  void initState() {
    super.initState();
    unawaited(widget.store.loadSchedules().catchError((Object _) {}));
  }

  Future<void> _act(String id, Future<void> Function() f) async {
    if (!_busy.add(id)) return;
    setState(() => _problem = null);
    try {
      await f();
    } on Object catch (e) {
      _problem = wordsOf(e);
    } finally {
      _busy.remove(id);
      if (mounted) setState(() {});
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.store,
    builder: (context, _) {
      final t = Ax.of(context), c = t.colors;
      final all = widget.store.schedules, now = widget.now();
      return PageFrame([
        if (all.isEmpty) ...[
          Text('Nothing is scheduled', textAlign: TextAlign.center, style: t.type.heading),
          const SizedBox(height: 8),
          Text(
            'Have the same thing done every morning, every few hours, or once at a time you choose. '
            'Each start is a session of its own, and asks you first as any other does.',
            textAlign: TextAlign.center,
            style: t.type.ui.ink(c.ink2),
          ),
          const SizedBox(height: 20),
          Center(
            child: AxButton(
              label: 'New schedule',
              icon: AxIcon.plus,
              tone: AxTone.primary,
              onPressed: widget.onNew,
            ),
          ),
        ] else ...[
          Row(
            children: [
              Expanded(
                child: Text(
                  'Each start is a session of its own, and asks you first.',
                  style: t.type.ui.ink(c.ink2),
                ),
              ),
              const SizedBox(width: 16),
              AxButton(label: 'New schedule', icon: AxIcon.plus, onPressed: widget.onNew),
            ],
          ),
          const SizedBox(height: 12),
          Card([for (final k in all) _row(context, k, now)]),
        ],
        const SizedBox(height: 14),
        Text(
          'Axiom stays in the background while one is on, also without a window. Nothing starts '
          'while this computer sleeps or, after it has been restarted, before Axiom has been '
          'opened. What was missed by less than six hours is then started once.',
          textAlign: all.isEmpty ? TextAlign.center : TextAlign.start,
          style: t.type.label.ink(c.ink3),
        ),
      ], problem: _problem);
    },
  );

  Widget _row(BuildContext context, ScheduleInfo k, DateTime now) {
    final t = Ax.of(context), c = t.colors, s = widget.store;
    final name = oneLine(literal(k.what.name), 80), x = k.what.execution;
    final busy = _busy.contains(k.id);
    final model = x.model;
    final known = model == null
        ? null
        : s.modelsOf(x.connection ?? '')?.where((m) => m.id == model).firstOrNull?.name;
    final folder = s.folderAt(k.what.workspace)?.name ?? _tail(k.what.workspace);
    // The last, and what is at work: it may wait for its person behind times that were skipped.
    final short = [
      for (final (i, x) in k.past.indexed)
        if (i == 0 || _isOpen(x)) x,
    ];
    final past = _open.contains(k.id) ? k.past : short;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: t.type.uiMedium.ink(k.on ? c.ink1 : c.ink2),
                  ),
                  const SizedBox(height: 1),
                  Text(
                    [
                      whenWords(k.what.when, now),
                      // Of one that comes once, that is said already.
                      if (k.next case final n? when k.what.when is! OnceAt)
                        'next ${momentWords(n, now)}',
                      if (!k.on && k.stopped == null) isOver(k, now) ? 'over' : 'paused',
                    ].join(', '),
                    style: t.type.label.ink(c.ink2),
                  ),
                  Text(
                    [
                      if (model != null)
                        oneLine(modelName(model, known), 60)
                      else
                        oneLine(s.harnessName(x.harness), 60),
                      ?_access[k.what.access],
                      oneLine(literal(folder), 60),
                      if (k.what.apart) 'separate copy',
                    ].join(' · '),
                    style: t.type.label.ink(c.ink3),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 12),
            AxPopover(
              width: MediaQuery.textScalerOf(context).scale(220),
              alignEnd: true,
              anchor: (_, open, toggle) => AxButton.icon(
                AxIcon.more,
                label: 'More of $name',
                tone: AxTone.quiet,
                engaged: open,
                onPressed: toggle,
              ),
              panel: (_, close) => AxMenu<_Do>(
                label: name,
                items: [
                  AxMenuItem(
                    _Do.run,
                    'Run now',
                    enabled: !busy && !_atWork(k),
                    why: 'its last one is not done',
                  ),
                  const AxMenuItem(_Do.edit, 'Edit…'),
                  const AxMenuItem(_Do.remove, 'Remove…'),
                ],
                onChosen: (v) {
                  close();
                  switch (v) {
                    case _Do.run:
                      unawaited(_act(k.id, () => s.runSchedule(k.id)));
                    case _Do.edit:
                      widget.onEdit(k);
                    case _Do.remove:
                      setState(() => _leaving = k.id);
                  }
                },
              ),
            ),
            const SizedBox(width: 6),
            SizedBox(
              height: t.density.control,
              child: Center(
                child: AxSwitch(
                  label: 'On: $name',
                  value: k.on,
                  onChanged: busy
                      ? null
                      : (v) => unawaited(_act(k.id, () => s.turnSchedule(k.id, v))),
                ),
              ),
            ),
          ],
        ),
        if (k.stopped case final why?)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Padding(
                  padding: const EdgeInsets.only(top: 1),
                  child: AxGlyph(AxIcon.warn, color: c.faultText),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    'Turned off. ${oneLine(visible(why), 200)}',
                    style: t.type.label.ink(c.faultText),
                  ),
                ),
              ],
            ),
          ),
        if (past.isNotEmpty) const SizedBox(height: 4),
        for (final (i, x) in past.indexed)
          Row(
            children: [
              Expanded(child: _turn(t, x, now)),
              if (i == 0 && k.past.length > short.length)
                AxButton(
                  label: _open.contains(k.id) ? 'Less' : 'Earlier',
                  tone: AxTone.quiet,
                  size: MediaQuery.textScalerOf(context).scale(26),
                  onPressed: () =>
                      setState(() => _open.contains(k.id) ? _open.remove(k.id) : _open.add(k.id)),
                ),
            ],
          ),
        if (_leaving == k.id)
          Padding(
            padding: const EdgeInsets.only(top: 10, bottom: 2),
            child: Wrap(
              spacing: 8,
              runSpacing: 8,
              alignment: WrapAlignment.end,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Text('Remove it? The sessions it has begun stay.', style: t.type.label.ink(c.ink2)),
                AxButton(
                  label: 'Keep',
                  autofocus: true,
                  onPressed: () => setState(() => _leaving = null),
                ),
                AxButton(
                  label: 'Remove',
                  onPressed: busy
                      ? null
                      : () => unawaited(
                          _act(k.id, () async {
                            await s.removeSchedule(k.id);
                            _leaving = null;
                          }),
                        ),
                ),
              ],
            ),
          ),
      ],
    );
  }

  static bool _isOpen(Turn t) => t.came == Came.started && t.outcome == null;
  static bool _atWork(ScheduleInfo k) => k.past.any(_isOpen);

  /// The line of one time it came, and the way to what it began.
  Widget _turn(AxTheme t, Turn x, DateTime now) {
    final c = t.colors, session = x.session;
    final asks = widget.store.needs.any((w) => w.open && w.session == session);
    final (state, words) = turnWords(x, now, asks: asks);
    Widget line({bool hovered = false}) => Ground(
      hovered ? c.hover : null,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 26),
        child: Row(
          children: [
            SizedBox(width: 16, child: Center(child: AxLamp(state))),
            const SizedBox(width: 8),
            Flexible(
              child: Text(
                words,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: t.type.label.ink(hovered ? c.ink1 : c.ink2),
              ),
            ),
            if (session != null) ...[
              const SizedBox(width: 4),
              AxGlyph(AxIcon.right, color: c.ink3),
              const SizedBox(width: 4),
            ],
          ],
        ),
      ),
    );
    return session == null
        ? line()
        : Pressable(
            label: '$words. Open its session',
            onPressed: () => widget.onOpen(session),
            builder: (_, s) => line(hovered: s.hovered || s.focused),
          );
  }
}

String _tail(String f) => f.split(RegExp(r'[/\\]')).lastWhere((x) => x.isNotEmpty, orElse: () => f);

enum _Kind { days, every, once }

/// A schedule while it is set up: what a new session is, with a name and a time.
class ScheduleDraft extends StartDraft {
  ScheduleDraft(super.store, {this.was, this.now = DateTime.now}) {
    time.addListener(notifyListeners);
    final k = was;
    if (k == null) return;
    final w = k.what;
    take(w.execution, at: w.workspace, access: w.access, trust: w.trust, apart: w.apart);
    name.text = w.name;
    say.text = w.text;
    switch (w.when) {
      case OnceAt(day: final d, :final minute):
        _kind = _Kind.once;
        day = d;
        time.text = clockWords(minute);
      case OnDays(:final minute, days: final d):
        days = d.isEmpty ? {1, 2, 3, 4, 5, 6, 7} : {...d};
        time.text = clockWords(minute);
      case EveryMinutes(:final minutes):
        _kind = _Kind.every;
        every = minutes;
      case UnknownWhen():
    }
  }

  @override
  bool get attaches => false;

  /// What is changed; null: another is made.
  final ScheduleInfo? was;

  /// The host has it.
  bool saved = false;
  final DateTime Function() now;
  final time = TextEditingController(text: '09:00');
  _Kind _kind = _Kind.days;
  Set<int> days = {1, 2, 3, 4, 5};
  int every = 120;
  late String day = dayKey(_in(1));

  DateTime _in(int days) {
    final n = now();
    return DateTime(n.year, n.month, n.day + days);
  }

  /// `9`, `9:30`, `21.05`, `9 pm`: the minute of the day, or null.
  static int? minuteOf(String s) {
    final m = RegExp(
      r'^(\d{1,2})(?:[:.](\d{2}))?\s*([ap])?\.?(?:m\.?)?$',
      caseSensitive: false,
    ).firstMatch(s.trim());
    if (m == null) return null;
    var h = int.parse(m[1]!);
    final min = int.parse(m[2] ?? '0');
    if (m[3]?.toLowerCase() case final half?) {
      if (h < 1 || h > 12) return null;
      h = h % 12 + (half == 'p' ? 12 : 0);
    }
    return h > 23 || min > 59 ? null : h * 60 + min;
  }

  When? get when {
    if (_kind == _Kind.every) return EveryMinutes(every);
    final m = minuteOf(time.text);
    if (m == null) return null;
    if (_kind == _Kind.once) return OnceAt(day, m);
    return days.isEmpty ? null : OnDays(m, days.length == 7 ? const [] : (days.toList()..sort()));
  }

  @override
  String get heading => was == null ? 'What should be done, and when?' : 'Edit the schedule';
  @override
  String get act => 'Save schedule';
  @override
  AxIcon get sign => AxIcon.check;
  @override
  String get asks => 'What it should do each time';
  @override
  String get names => 'Name, such as Morning review';
  @override
  String get to => 'to save it';
  @override
  String get doing => 'Saving';
  @override
  String? get wants {
    if (_kind != _Kind.every && minuteOf(time.text) == null) return 'Write a time such as 09:00';
    if (_kind == _Kind.days && days.isEmpty) return 'Choose a day';
    if (_kind == _Kind.once) {
      final n = now(), today = dayKey(n);
      final m = minuteOf(time.text)!;
      if (day.compareTo(today) < 0 || day == today && m <= n.hour * 60 + n.minute) {
        return 'Choose a later time';
      }
    }
    return null;
  }

  @override
  Widget over(BuildContext context) => _WhenLine(this);

  /// Saves it. Its id, or null if it was refused.
  @override
  Future<String?> start(Connection? c, bool Function() shown) async {
    final w = when;
    if (w == null || busy) return null;
    change(() {
      busy = true;
      problem = null;
    });
    try {
      final k = was;
      // One its person paused stays so; one that is over, or that the host stopped, is meant again.
      final on = k == null || k.on || k.stopped != null || isOver(k, now());
      await store.setSchedule(
        Schedule(
          name: name.text.trim(),
          workspace: wholePath(folder.text.trim()),
          execution: execution(c),
          access: access,
          trust: trusted,
          apart: worksApart,
          text: say.text.trim(),
          when: w,
        ),
        id: k?.id,
        on: on,
      );
      saved = true;
      return k?.id ?? '';
    } on Object catch (e) {
      problem = wordsOf(e);
      return null;
    } finally {
      busy = false;
      tell();
    }
  }

  @override
  void dispose() {
    time.dispose();
    super.dispose();
  }
}

/// When it starts, over the words: on days, every so often, or once.
class _WhenLine extends StatelessWidget {
  const _WhenLine(this.d);
  final ScheduleDraft d;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, now = d.now();
    Widget time() => Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Text('at', style: t.type.label.ink(c.ink3)),
        const SizedBox(width: 8),
        SizedBox(
          width: MediaQuery.textScalerOf(context).scale(72),
          child: AxField(
            label: 'Time',
            placeholder: '09:00',
            controller: d.time,
            sunken: true,
            error: d.time.text.trim().isEmpty || ScheduleDraft.minuteOf(d.time.text) != null
                ? null
                : '',
          ),
        ),
      ],
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(AxSpace.edge, 10, AxSpace.edge, 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Wrap(
            spacing: 14,
            runSpacing: 8,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              AxSegments<_Kind>(
                label: 'Starts',
                items: const [
                  (_Kind.days, 'On days', null),
                  (_Kind.every, 'Every', null),
                  (_Kind.once, 'Once', null),
                ],
                value: d._kind,
                onChanged: (v) => d.change(() => d._kind = v),
              ),
              switch (d._kind) {
                _Kind.days => Semantics(
                  container: true,
                  explicitChildNodes: true,
                  label: 'Days',
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      for (var i = 1; i <= 7; i++)
                        _Day(
                          i,
                          on: d.days.contains(i),
                          onPressed: () =>
                              d.change(() => d.days.contains(i) ? d.days.remove(i) : d.days.add(i)),
                        ),
                    ],
                  ),
                ),
                _Kind.every => AxSelect<int>(
                  label: 'Every',
                  named: false,
                  items: [
                    for (final m in {
                      ...const [15, 30, 60, 120, 240, 480, 720],
                      d.every,
                    }.toList()..sort())
                      AxMenuItem(m, spanWords(m)),
                  ],
                  value: d.every,
                  onChanged: (v) => d.change(() => d.every = v),
                ),
                _Kind.once => AxSelect<String>(
                  label: 'Day',
                  named: false,
                  items: [
                    for (final k in {
                      d.day,
                      for (var i = 0; i < 31; i++) dayKey(d._in(i)),
                    }.toList()..sort())
                      AxMenuItem(k, _capital(dayWords(DateTime.parse(k), now))),
                  ],
                  value: d.day,
                  onChanged: (v) => d.change(() => d.day = v),
                ),
              },
              if (d._kind != _Kind.every)
                time()
              else
                Text('from when you save it', style: t.type.label.ink(c.ink3)),
            ],
          ),
          const SizedBox(height: 10),
          const Hairline(),
        ],
      ),
    );
  }
}

String _capital(String s) => s.isEmpty ? s : s[0].toUpperCase() + s.substring(1);

/// A day of the week that is among them, or not.
class _Day extends StatelessWidget {
  const _Day(this.day, {required this.on, required this.onPressed});
  final int day;
  final bool on;
  final VoidCallback onPressed;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final side = MediaQuery.textScalerOf(context).scale(28);
    return Padding(
      padding: const EdgeInsets.only(right: 3),
      child: Pressable(
        label: _wholeDays[day - 1],
        button: false,
        checked: on,
        onPressed: onPressed,
        builder: (_, s) => SizedBox.square(
          dimension: side,
          child: Surface(
            on
                ? c.key
                : s.hovered
                ? c.keyDown
                : c.track,
            radius: AxRadius.key,
            child: Center(
              child: Text(_days[day - 1][0], style: t.type.labelStrong.ink(on ? c.ink1 : c.ink3)),
            ),
          ),
        ),
      ),
    );
  }
}
