import 'package:flutter/widgets.dart';

import '../host/proto.dart';
import '../host/session_model.dart';
import '../ui/icons.dart';
import '../ui/tokens.dart';
import 'safe_text.dart';
import 'transcript_view.dart';

/// How a command came out, as its program reported it.
enum RanAs { noError, failed, stopped, background }

/// What a run changed, and what it ran once the last change was made: counted from what is on
/// record, whoever the harness is, and by no model. It says what ran and in what order, never that
/// anything is right.
class Afterwards {
  const Afterwards(this.files, this.ran);

  /// Files its editing tools reported a change of. What commands changed is not known.
  final Set<String> files;

  /// Commands that began after the last change had ended, the first first.
  final List<(String, RanAs)> ran;

  /// Of the run [run]; null where no change was reported in it.
  static Afterwards? of(Iterable<ItemModel> items, String run) {
    final files = <String>{};
    var last = -1;
    for (final i in items) {
      if (i.run != run || i.kind != ItemKind.tool || i.outcome != Outcome.completed) continue;
      final changed = ToolRow.patched(i);
      if (changed.isEmpty) continue;
      files.addAll(changed);
      if (i.endedSeq > last) last = i.endedSeq;
    }
    if (files.isEmpty) return null;
    return Afterwards(files, [
      for (final i in items)
        if (i.run == run && i.kind == ItemKind.tool && i.beganSeq > last && _commands(i.name))
          (_said(i), _as(i)),
    ]);
  }

  static bool _commands(String name) =>
      const {'command', 'terminal'}.contains(name.toLowerCase()) ||
      ToolRow.iconOf(name) == AxIcon.terminal;

  static String _said(ItemModel i) =>
      i.argsCut > 0 ? 'a command too long to keep' : oneLine(literal(ToolRow.detailOf(i.args)), 80);

  static RanAs _as(ItemModel i) {
    final args = i.args;
    if (args is Map && args['run_in_background'] == true) return RanAs.background;
    return switch (i.outcome) {
      Outcome.completed => RanAs.noError,
      Outcome.failed => RanAs.failed,
      _ => RanAs.stopped,
    };
  }

  /// So many commands are named: the last ones, which say how it stood at the end.
  static const named = 3;

  String get changed => files.length == 1 ? 'Changed 1 file.' : 'Changed ${files.length} files.';

  String get words {
    if (ran.isEmpty) return '$changed Nothing was run after the last change.';
    final left = ran.length - named;
    final shown = [
      for (final (command, how) in left > 0 ? ran.sublist(left) : ran)
        '$command (${switch (how) {
          RanAs.noError => 'no error',
          RanAs.failed => 'failed',
          RanAs.stopped => 'stopped',
          RanAs.background => 'in the background',
        }})',
    ];
    return '$changed After the last change it ran '
        '${left > 0 ? '$left more, then ' : ''}${shown.join(', ')}.';
  }
}

/// It, under the last answer of a run that ended.
class AfterwardsLine extends StatelessWidget {
  const AfterwardsLine(this.agent, {super.key});
  final AgentModel agent;

  static final _last = Expando<(String, int, Afterwards?)>();

  @override
  Widget build(BuildContext context) {
    final run = agent.endedRun;
    if (run == null || agent.loop) return const SizedBox.shrink();
    var known = _last[agent];
    if (known == null || known.$1 != run || known.$2 != agent.items.length) {
      known = (run, agent.items.length, Afterwards.of(agent.items, run));
      _last[agent] = known;
    }
    final a = known.$3;
    if (a == null) return const SizedBox.shrink();
    final t = Ax.of(context), c = t.colors;
    return Padding(
      padding: const EdgeInsets.only(top: 14),
      child: Text(a.words, style: t.type.ui.ink(c.ink3)),
    );
  }
}
