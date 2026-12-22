import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../patterns/model_name.dart';
import '../transcript/safe_text.dart';
import '../ui/marks.dart';
import '../ui/overlay.dart';
import '../ui/status.dart';
import '../ui/tokens.dart';
import 'plans.dart';
import 'schedules.dart';
import 'start.dart';

/// A count of tokens as one reads it: `1.2k`.
String tokensOf(int n) {
  String of(int unit, String mark) {
    final tenths = n * 10 ~/ unit;
    return tenths >= 1000 || tenths % 10 == 0
        ? '${tenths ~/ 10}$mark'
        : '${tenths ~/ 10}.${tenths % 10}$mark';
  }

  return n < 1000
      ? '$n'
      : n < 1000000
      ? of(1000, 'k')
      : n < 1000000000
      ? of(1000000, 'M')
      : of(1000000000, 'G');
}

/// An amount in its own currency, and how it is known where that is not from who charges.
String costOf(UsedCost c) {
  // What is less than a cent is not nothing.
  final amount = c.amount > 0 && c.amount < .01 ? '<0.01' : c.amount.toStringAsFixed(2);
  return [
    '$amount ${oneLine(literal(c.currency), 12)}',
    if (c.known == Known.estimated) 'estimated',
    if (c.known == Known.unknown) 'unconfirmed',
  ].join(' ');
}

/// What was used and what it cost, over time, as programs and providers said (decision 0037).
class UsagePage extends StatefulWidget {
  const UsagePage(this.store, {super.key});
  final HostStore store;
  @override
  State<UsagePage> createState() => _UsagePageState();
}

class _UsagePageState extends State<UsagePage> {
  int _days = 30;
  UsedBy _by = UsedBy.day;
  UsedSum? _sum;

  /// What [_sum] is by: while the next is asked for, the last stands as it was.
  UsedBy _of = UsedBy.day;
  String? _problem;
  int _asked = 0;

  @override
  void initState() {
    super.initState();
    unawaited(_ask());
  }

  // The clock is the tests' to set.
  // ignore: invalid_use_of_visible_for_testing_member
  DateTime get _now => EachMinute.clock();

  Future<void> _ask() async {
    final n = ++_asked, by = _by, now = _now;
    try {
      final sum = await widget.store.used(
        // Of the calendar: a day may have 23 hours.
        DateTime(now.year, now.month, now.day - _days + 1),
        DateTime(now.year, now.month, now.day + 1),
        by,
        now.timeZoneOffset,
      );
      if (!mounted || n != _asked) return;
      setState(() {
        _sum = sum;
        _of = by;
        _problem = null;
      });
    } on Object catch (e) {
      if (mounted && n == _asked) setState(() => _problem = wordsOf(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, s = _sum;
    return PageFrame(problem: _problem, [
      Wrap(
        spacing: 8,
        runSpacing: 8,
        children: [
          AxSelect<int>(
            label: 'Time',
            named: false,
            items: const [
              AxMenuItem(1, 'Today'),
              AxMenuItem(7, '7 days'),
              AxMenuItem(30, '30 days'),
              AxMenuItem(90, '90 days'),
            ],
            value: _days,
            onChanged: (v) {
              setState(() => _days = v);
              unawaited(_ask());
            },
          ),
          AxSelect<UsedBy>(
            label: 'By',
            items: const [
              AxMenuItem(UsedBy.day, 'Day'),
              AxMenuItem(UsedBy.model, 'Model'),
              AxMenuItem(UsedBy.account, 'Account'),
              AxMenuItem(UsedBy.session, 'Session'),
            ],
            value: _by,
            onChanged: (v) {
              setState(() => _by = v);
              unawaited(_ask());
            },
          ),
        ],
      ),
      const SizedBox(height: 16),
      if (s != null && s.rows.isEmpty)
        Text('Nothing was used in this time.', style: t.type.ui.ink(c.ink2))
      else if (s != null) ...[
        Card([_All(s.all)]),
        const SizedBox(height: 16),
        Card([
          // The last day first.
          for (final r in _of == UsedBy.day ? s.rows.reversed : s.rows)
            _Line(_named(r), r, _most(s), mark: _markOf(r)),
          if (s.more > 0) Text('And ${s.more} more', style: t.type.label.ink(c.ink3)),
        ]),
        const SizedBox(height: 12),
        Text(
          'As programs and providers said. Axiom knows no prices of its own.',
          style: t.type.label.ink(c.ink3),
        ),
      ],
    ]);
  }

  int _most(UsedSum s) => s.rows.fold(0, (n, r) => math.max(n, r.tokens ?? 0));

  ServiceMark? _markOf(UsedRow r) => switch (_of) {
    UsedBy.model => markOf(null, r.key),
    UsedBy.account => markOf(
      widget.store.connections.where((c) => c.id == r.key).firstOrNull?.provider,
      null,
      r.key == null ? r.harness : null,
    ),
    _ => null,
  };

  String _named(UsedRow r) {
    final key = r.key;
    switch (_of) {
      case UsedBy.day:
        final day = key == null ? null : DateTime.tryParse(key);
        if (day == null) return 'A day that is not known';
        final words = dayWords(day, _now);
        return words[0].toUpperCase() + words.substring(1);
      case UsedBy.model:
        return key == null ? 'A model nobody named' : oneLine(modelName(key), 60);
      case UsedBy.session:
        return key == null
            ? 'Sessions that were removed'
            : r.name == null || r.name!.trim().isEmpty
            ? 'No name'
            : oneLine(literal(r.name!), 80);
      case UsedBy.account:
        final harness = r.harness == null
            ? null
            : oneLine(literal(widget.store.harnessName(r.harness!)), 40);
        if (key == null) {
          return harness == null ? 'An account nobody named' : '$harness, its own sign-in';
        }
        final c = widget.store.connections.where((c) => c.id == key).firstOrNull;
        final name = c == null ? 'An account that was removed' : oneLine(literal(c.name), 60);
        return harness == null ? name : '$name, in $harness';
    }
  }
}

String _runs(int n) => n == 1 ? '1 run' : '$n runs';

/// The parts of a sum, as far as anybody said them.
List<(String, int)> _parts(UsedRow r) => [
  if (r.input case final n?) ('read', n),
  if (r.cacheRead case final n?) ('from the cache', n),
  if (r.cacheWrite case final n?) ('into the cache', n),
  if (r.output case final n?) ('written', n),
];

String _partWords(UsedRow r) => [
  for (final (what, n) in _parts(r)) '${tokensOf(n)} $what',
  if (r.reasoning case final n? when n > 0) '${tokensOf(n)} of it thinking',
].join(', ');

String _how(Known? k) => switch (k) {
  Known.estimated => ', estimated',
  Known.unknown => ', unconfirmed',
  _ => '',
};

/// All of it, with what nobody said.
class _All extends StatelessWidget {
  const _All(this.all);
  final UsedRow all;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, r = all;
    Widget line(String what, String said, {String? note}) => MergeSemantics(
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 4),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // What there is no room for beside its name stands under it.
            Wrap(
              alignment: WrapAlignment.spaceBetween,
              spacing: 16,
              children: [
                Text(what, style: t.type.uiMedium),
                Text(said, textAlign: TextAlign.end, style: t.type.uiMedium),
              ],
            ),
            if (note != null) Text(note, style: t.type.label.ink(c.ink3)),
          ],
        ),
      ),
    );
    final paid = r.costs.where((c) => c.paid).toList();
    final would = r.costs.where((c) => !c.paid).toList();
    final parts = _partWords(r);
    final missing = [
      if (r.untold > 0) 'Of ${r.untold} of ${_runs(r.runs)}, nobody said the tokens.',
      if (r.unpriced > 0) 'Of ${r.unpriced} of ${_runs(r.runs)}, nobody said a cost.',
    ].join(' ');
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        line(
          'Tokens',
          r.tokens == null ? 'Not known' : '${tokensOf(r.tokens!)}${_how(r.known)}',
          note: parts.isEmpty ? null : parts,
        ),
        // One under the other: they are not to be added up.
        if (paid.isNotEmpty) line('Paid by use', paid.map(costOf).join('\n')),
        if (would.isNotEmpty)
          line(
            'What the API would have charged',
            would.map(costOf).join('\n'),
            note: 'For what ran on a plan or on a program\'s own sign-in. Not a bill.',
          ),
        if (paid.isEmpty && would.isEmpty) line('Cost', 'Not known'),
        if (missing.isNotEmpty) ...[
          const SizedBox(height: 4),
          Text(missing, style: t.type.label.ink(c.ink3)),
        ],
      ],
    );
  }
}

/// One row: whose, how much, and that beside the others as a bar.
class _Line extends StatelessWidget {
  const _Line(this.name, this.row, this.most, {this.mark});
  final String name;
  final UsedRow row;
  final int most;
  final ServiceMark? mark;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final tokens = row.tokens, parts = _partWords(row);
    final said = tokens == null
        ? 'Tokens not known'
        : '${tokensOf(tokens)} ${tokens == 1 ? 'token' : 'tokens'}${_how(row.known)}';
    final paid = row.costs.where((c) => c.paid).map(costOf).join(', ');
    final would = row.costs.where((c) => !c.paid).map(costOf).join(', ');
    final costs = [
      if (paid.isNotEmpty) 'Paid $paid.',
      if (would.isNotEmpty) 'The API would have charged $would.',
      if (row.costs.isEmpty)
        'Cost not known'
      else if (row.unpriced > 0)
        'Of ${row.unpriced} of ${_runs(row.runs)} not known.',
    ].join(' ');
    return Semantics(
      container: true,
      label: [
        name,
        if (tokens == null) said else '$said: $parts',
        costs,
        if (row.runs > 0) _runs(row.runs),
      ].join('. ').replaceAll('..', '.'),
      excludeSemantics: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              if (mark case final m?) ...[AxServiceMark(m, size: 14), const SizedBox(width: 8)],
              Expanded(
                child: Text(
                  name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: t.type.uiMedium,
                ),
              ),
              const SizedBox(width: 16),
              Text(said, style: tokens == null ? t.type.ui.ink(c.ink3) : t.type.uiMedium),
            ],
          ),
          const SizedBox(height: 6),
          AxMeter(
            label: name,
            value: tokens == null || most == 0 ? null : tokens / most,
            provenance: switch (row.known) {
              Known.reported => Provenance.reported,
              Known.measured => Provenance.measured,
              Known.estimated => Provenance.estimated,
              _ => Provenance.unknown,
            },
            // The most is no limit.
            warnAt: 2,
            color: mark?.color(c),
          ),
          const SizedBox(height: 6),
          Wrap(
            alignment: WrapAlignment.spaceBetween,
            spacing: 16,
            children: [
              if (parts.isNotEmpty) Text(parts, style: t.type.small.ink(c.ink3)),
              Text(costs, style: t.type.small.ink(row.costs.isEmpty ? c.ink3 : c.ink2)),
            ],
          ),
        ],
      ),
    );
  }
}
