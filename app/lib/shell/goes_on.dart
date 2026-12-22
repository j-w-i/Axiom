import 'dart:async';

import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/session_model.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/status.dart';
import '../ui/tokens.dart';
import 'drafts.dart';
import 'start.dart';

/// The names under which agents are told to go on: the same for one run, however often and from
/// wherever it is pressed, so that it is one run that begins.
final _keys = <String, String>{};
String _keyOf(String run) {
  if (_keys.length > 200) _keys.clear();
  return _keys.putIfAbsent(run, freshKey);
}

/// Has it go on. What came of it is false if its program does not know what was said, and nothing has
/// begun.
Future<bool> goOn(
  HostStore s,
  String session,
  String agent,
  String run, {
  bool anew = false,
}) async => !(await s.goOn(session, agent, run, key: _keyOf(run), anew: anew)).anew;

/// The way on from a run that was cut short. If the agent's program cannot take up what was said, that
/// is said, and it can begin again.
class GoesOn extends StatefulWidget {
  const GoesOn(this.store, this.session, this.agent, {super.key, this.live = true});
  final HostStore store;
  final String session;
  final AgentModel agent;

  /// The host answers.
  final bool live;
  @override
  State<GoesOn> createState() => _GoesOnState();
}

class _GoesOnState extends State<GoesOn> {
  bool _asks = false;

  /// Of this run: its program has forgotten.
  String? _forgot, _problem;

  Future<void> _go(String run) async {
    setState(() {
      _asks = true;
      _problem = null;
    });
    try {
      final on = await goOn(
        widget.store,
        widget.session,
        widget.agent.id,
        run,
        anew: _forgot == run,
      );
      if (mounted && !on) setState(() => _forgot = run);
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    } finally {
      if (mounted) setState(() => _asks = false);
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.agent,
    builder: (context, _) {
      final a = widget.agent, run = a.lastRun;
      if (!a.cutShort || run == null) return const SizedBox.shrink();
      final t = Ax.of(context), c = t.colors;
      final forgot = _forgot == run;
      final words = _problem == null
          ? forgot
                ? '${oneLine(literal(widget.store.harnessName(a.execution.harness)), 40)} does not '
                      'have what was said before.'
                : null
          : oneLine(literal(_problem!), 300);
      return Padding(
        padding: const EdgeInsets.only(left: 22, top: 8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (words != null)
              Semantics(
                liveRegion: true,
                child: Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: Text(words, style: t.type.ui.ink(_problem == null ? c.ink3 : c.faultText)),
                ),
              ),
            AxButton(
              label: forgot ? 'Begin again with your last message' : 'Continue',
              onPressed: _asks || !widget.live ? null : () => unawaited(_go(run)),
            ),
          ],
        ),
      );
    },
  );
}

/// Asks once before all go on that were cut short.
class AllGoOn extends StatelessWidget {
  const AllGoOn(this.count, {required this.onYes, required this.onNo, super.key});
  final int count;
  final VoidCallback onYes, onNo;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Padding(
      padding: const EdgeInsets.fromLTRB(AxSpace.gutter, 4, 14, 12),
      child: Row(
        children: [
          const AxLamp(AgentState.paused),
          const SizedBox(width: 10),
          Expanded(
            child: Semantics(
              liveRegion: true,
              child: Text(
                'Continue ${agents(count)}? Each program is started again, and asks you first.',
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: t.type.ui.ink(c.ink2),
              ),
            ),
          ),
          const SizedBox(width: 12),
          // Where the keyboard is first: the Enter that chose it in the search is no yes.
          AxButton(label: 'Not now', tone: AxTone.quiet, autofocus: true, onPressed: onNo),
          const SizedBox(width: 6),
          AxButton(label: 'Continue all', tone: AxTone.primary, onPressed: onYes),
        ],
      ),
    );
  }

  static String agents(int n) => n == 1 ? 'one agent' : '$n agents';
}
