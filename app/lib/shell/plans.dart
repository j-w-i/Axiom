import 'dart:async';

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../patterns/models.dart';
import '../patterns/usage.dart';
import '../transcript/safe_text.dart';
import '../ui/icons.dart';
import '../ui/marks.dart';
import '../ui/status.dart';
import '../ui/tokens.dart';
import 'start.dart';

/// From here on a person is warned before they begin something on an account.
const nearly = .9;

/// Older than this, a figure is shown with its age.
const _old = Duration(minutes: 10);

const _days = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
const _months = [
  ...['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun'],
  ...['Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'],
];

/// A time as one says it now: the hour, with its day where that is another.
String clockOf(int ms, DateTime now) {
  final d = DateTime.fromMillisecondsSinceEpoch(ms);
  String two(int n) => '$n'.padLeft(2, '0');
  final hour = '${two(d.hour)}:${two(d.minute)}';
  final days = DateTime.utc(
    d.year,
    d.month,
    d.day,
  ).difference(DateTime.utc(now.year, now.month, now.day)).inDays;
  if (days == 0) return hour;
  if (days.abs() < 7) return '${_days[d.weekday - 1]} $hour';
  return '${d.day} ${_months[d.month - 1]}';
}

/// How long that is, to the minute, and beyond a day to the hour.
String spanOf(Duration d) {
  final m = d.inSeconds <= 60 ? 1 : (d.inSeconds / 60).ceil();
  final parts = m >= 1440
      ? [(m ~/ 1440, 'd'), (m % 1440 ~/ 60, 'h')]
      : [(m ~/ 60, 'h'), (m % 60, 'min')];
  return [
    for (final (n, of) in parts)
      if (n > 0) '$n $of',
  ].join(' ');
}

DateTime _at(int ms) => DateTime.fromMillisecondsSinceEpoch(ms);

/// How far a window will have been used when it resets, if it goes on as it has since it began, and
/// when that would be all of it. Axiom's own arithmetic; nothing where a part of it is not known, or
/// where too little of the window has gone to say.
({double share, DateTime? out})? paceOf(PlanWindow w, DateTime now) {
  final used = w.used, resets = w.resetsAt, minutes = w.minutes;
  if (w.reached || used == null || used <= 0 || used >= 1) return null;
  if (resets == null || minutes == null || w.at <= 0 || !_at(resets).isAfter(now)) return null;
  final whole = minutes * 60000;
  final gone = whole - (resets - w.at);
  if (gone < whole * .05 || gone > whole) return null;
  final share = used * whole / gone;
  if (share <= 1) return (share: share, out: null);
  final out = w.at + (gone * (1 - used) / used).round();
  // It was said to be used up by now, and is not known to be.
  return _at(out).isAfter(now) ? (share: 1, out: _at(out)) : null;
}

String _named(PlanWindow w) => oneLine(literal(w.name), 40);

/// A window as it is drawn now.
UsageWindow windowOf(PlanWindow w, DateTime now) {
  final resets = w.resetsAt, called = _named(w);
  final name = called.isEmpty ? called : called[0].toUpperCase() + called.substring(1);
  if (resets != null && !_at(resets).isAfter(now)) {
    return UsageWindow(
      name,
      null,
      'not known',
      Provenance.unknown,
      note: 'It reset ${_when(resets, now)}. What was used since then, its program has not said.',
    );
  }
  final pace = paceOf(w, now);
  final said = w.at > 0 && now.difference(_at(w.at)) > _old ? 'As of ${clockOf(w.at, now)}.' : null;
  final goes = pace == null
      ? null
      : pace.out == null
      ? 'At this pace it lasts.'
      : 'At this pace it is used up about ${clockOf(pace.out!.millisecondsSinceEpoch, now)}.';
  return UsageWindow(
    name,
    w.used,
    w.reached
        ? 'reached'
        : w.used == null
        ? 'not said'
        // 99.6 % is not all of it.
        : '${(w.used! * 100).floor()}%',
    w.used == null
        ? Provenance.unknown
        : switch (w.known) {
            Known.reported => Provenance.reported,
            Known.measured => Provenance.measured,
            Known.estimated => Provenance.estimated,
            Known.unknown => Provenance.unknown,
          },
    resets: resets == null
        ? null
        : 'in ${spanOf(_at(resets).difference(now))} (${clockOf(resets, now)})',
    reached: w.reached,
    ahead: pace?.share,
    note: [?said, ?goes].join(' ').ifNotEmpty,
  );
}

extension on String {
  String? get ifNotEmpty => isEmpty ? null : this;
}

/// `at 14:20`, or `on 3 Dec` where no hour is said.
String _when(int ms, DateTime now) {
  final s = clockOf(ms, now);
  return s.contains(':') ? 'at $s' : 'on $s';
}

/// What a row says of an agent that has reached one.
String limitWords(int? resetsAt) {
  // ignore: invalid_use_of_visible_for_testing_member
  final now = EachMinute.clock();
  if (resetsAt == null) return 'has reached a limit';
  final when = clockOf(resetsAt, now);
  return _at(resetsAt).isAfter(now) ? 'limit, resets $when' : 'limit, reset $when';
}

/// An account of a program that says how much of its plan is used.
class PlanAccount {
  const PlanAccount(this.harness, this.account, this.windows);
  final HarnessInfo harness;

  /// Null: the program's own sign-in.
  final Connection? account;
  final List<PlanWindow> windows;

  String get name => switch (account) {
    final a? => oneLine(literal(a.name), 60),
    null => 'its own sign-in',
  };
}

/// Those there are, those of one program together, its own sign-in first.
List<PlanAccount> planAccounts(HostStore s) => [
  for (final h in s.harnesses)
    if (h.tellsLimits && h.program != null) ...[
      PlanAccount(h, null, s.planOf(h.id, null)),
      for (final c in s.accountsOf(h.id)) PlanAccount(h, c, s.planOf(h.id, c.id)),
    ],
];

/// Built again each minute while it is there: what it says has a time in it.
class EachMinute extends StatefulWidget {
  const EachMinute(this.builder, {super.key});
  final Widget Function(BuildContext context, DateTime now) builder;

  /// The time, for the tests.
  @visibleForTesting
  static DateTime Function() clock = DateTime.now;
  @override
  State<EachMinute> createState() => _EachMinuteState();
}

class _EachMinuteState extends State<EachMinute> {
  late final Timer _timer = Timer.periodic(const Duration(minutes: 1), (_) {
    if (mounted && SchedulerBinding.instance.framesEnabled) setState(() {});
  });

  @override
  void initState() {
    super.initState();
    _timer;
  }

  @override
  void dispose() {
    _timer.cancel();
    super.dispose();
  }

  @override
  // The clock is the tests' to set.
  // ignore: invalid_use_of_visible_for_testing_member
  Widget build(BuildContext context) => widget.builder(context, EachMinute.clock());
}

/// How much of each account's plan is used, before anything is begun on it. The page it is on listens
/// to the store.
class PlansPart extends StatelessWidget {
  const PlansPart(this.store, {super.key, this.known = false});
  final HostStore store;

  /// Only what something is known of: where one did not come to look for it.
  final bool known;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final all = planAccounts(store).where((a) => !known || a.windows.isNotEmpty).toList();
    if (all.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(bottom: 24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Semantics(header: true, child: Text('Plans', style: t.type.title)),
          const SizedBox(height: 4),
          Text(
            'How much of each is used, as its program says while it works. Nothing moves from one '
            'account to another by itself.',
            style: t.type.label.ink(c.ink3),
          ),
          const SizedBox(height: 12),
          EachMinute((context, now) => Card([for (final a in all) _line(context, a, now)])),
        ],
      ),
    );
  }

  Widget _line(BuildContext context, PlanAccount a, DateTime now) {
    final t = Ax.of(context), c = t.colors;
    final mark = markOf(null, null, a.harness.id);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Padding(
          padding: const EdgeInsets.only(top: 1),
          child: mark != null
              ? AxServiceMark(mark, size: 16)
              : AxGlyph(AxIcon.terminal, color: c.ink3),
        ),
        const SizedBox(width: 12),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                oneLine(a.harness.name, 60),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: t.type.uiMedium,
              ),
              Text(
                a.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: t.type.small.ink(c.ink3),
              ),
              if (a.windows.isEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: Text(
                    'Its program has not said how much is used. It says so while it works.',
                    style: t.type.small.ink(c.ink3),
                  ),
                )
              else
                PlanWindows([for (final w in a.windows) windowOf(w, now)], hue: mark?.color(c)),
            ],
          ),
        ),
      ],
    );
  }
}

/// Over Accounts in the sidebar: of each service whose program has said something, how much of the
/// tightest window is used. Opened, all of its accounts.
class PlanKeys extends StatelessWidget {
  const PlanKeys(this.store, {required this.onAccounts, super.key, this.on});
  final HostStore store;
  final VoidCallback onAccounts;

  /// What the agent that is shown runs on: its account is the one that stands there.
  final Execution? on;

  @override
  Widget build(BuildContext context) {
    final by = <String, List<PlanAccount>>{};
    for (final a in planAccounts(store)) {
      (by[a.harness.id] ??= []).add(a);
    }
    by.removeWhere((_, all) => all.every((a) => a.windows.isEmpty));
    if (by.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(bottom: 2),
      child: EachMinute(
        // Beside each other while there is room: a figure that is cut off is none.
        (context, now) => Wrap(
          children: [
            for (final MapEntry(key: id, value: all) in by.entries)
              UsageKey(_service(id, all, now), onLink: onAccounts),
          ],
        ),
      ),
    );
  }

  ServiceView _service(String id, List<PlanAccount> all, DateTime now) {
    int said(PlanAccount a) => a.windows.fold(0, (n, w) => w.at > n ? w.at : n);
    final here = on?.harness == id
        ? all.where((a) => a.account?.id == on?.connection && a.windows.isNotEmpty).firstOrNull
        : null;
    // Otherwise the one that was used last.
    final shown = here ?? all.reduce((a, b) => said(b) > said(a) ? b : a);
    return ServiceView(
      name: oneLine(all.first.harness.name, 40),
      mark: markOf(null, null, id),
      active: shown.account?.id ?? '',
      accounts: [
        for (final a in all)
          AccountView(
            id: a.account?.id ?? '',
            name: a.account == null ? 'Its own sign-in' : a.name,
            lane: 'plan, through ${oneLine(a.harness.name, 40)}',
            identity: '',
            windows: [for (final w in a.windows) windowOf(w, now)],
          ),
      ],
    );
  }
}

/// The tightest window of an account that is nearly used up, or is.
PlanWindow? tightOf(HostStore s, String harness, String? connection, DateTime now) {
  final all = [
    for (final w in s.planOf(harness, connection))
      if ((w.reached || (w.used ?? 0) >= nearly) &&
          !(w.resetsAt != null && !_at(w.resetsAt!).isAfter(now)))
        w,
  ];
  double rank(PlanWindow w) => w.reached ? 2 : w.used!;
  return all.isEmpty ? null : all.reduce((a, b) => rank(b) > rank(a) ? b : a);
}

/// Said before something is begun on an account that has little left. It warns; it chooses nothing.
class PlanWarning extends StatelessWidget {
  const PlanWarning(this.store, this.harness, this.connection, {super.key});
  final HostStore store;
  final String harness;
  final String? connection;

  @override
  Widget build(BuildContext context) {
    // Without anything to warn of, nothing that has a clock.
    if (store.planOf(harness, connection).isEmpty) return const SizedBox.shrink();
    return EachMinute((context, now) {
      final w = tightOf(store, harness, connection, now);
      if (w == null) return const SizedBox.shrink();
      final v = windowOf(w, now);
      final of = w.id == 'plan' ? '' : ' (${_named(w)})';
      final what = w.reached
          ? 'The limit of this account\'s plan is reached$of.'
          : '${v.text} of this account\'s plan is used$of.';
      if (v.resets == null) return _Said(what);
      // How long it still is changes with every minute: aloud, only when.
      return _Said(
        '$what It resets ${v.resets}.',
        spoken: '$what It resets ${_when(w.resetsAt!, now)}.',
      );
    });
  }
}

/// Over the composer of an agent whose last run ended because what it runs on was spent.
class LimitLine extends StatelessWidget {
  const LimitLine(this.limit, {super.key});
  final LimitStop limit;

  @override
  Widget build(BuildContext context) => EachMinute((context, now) {
    if (limit.billing) {
      return const _Said('Its account cannot be billed. That is settled with the provider.');
    }
    final resets = limit.resetsAt;
    final of = switch (limit.window) {
      final w? when w != 'plan' => ' (${oneLine(literal(w), 40)})',
      _ => '',
    };
    return resets == null
        ? _Said('Plan limit reached$of. When it resets, its program has not said.')
        : _at(resets).isAfter(now)
        ? _Said('Plan limit reached$of. Resets ${_when(resets, now)}.')
        : _Said('The plan\'s limit$of reset ${_when(resets, now)}. It can go on.', warns: false);
  });
}

class _Said extends StatelessWidget {
  const _Said(this.words, {this.warns = true, this.spoken});
  final String words;

  /// Where that is something else: said again whenever it changes.
  final String? spoken;
  final bool warns;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Semantics(
      liveRegion: true,
      label: spoken,
      excludeSemantics: spoken != null,
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: AxGlyph(
              warns ? AxIcon.warn : AxIcon.check,
              color: warns ? c.attentionText : c.ink3,
            ),
          ),
          const SizedBox(width: 8),
          Expanded(child: Text(words, style: t.type.ui.ink(c.ink2))),
        ],
      ),
    );
  }
}
