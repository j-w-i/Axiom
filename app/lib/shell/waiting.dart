import 'dart:async';

import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../host/session_model.dart';
import '../transcript/transcript_view.dart';
import '../ui/controls.dart';
import '../ui/tokens.dart';
import 'drafts.dart';
import 'start.dart';

/// What has been said to an agent and it has not heard, after everything it has: with what can still
/// be done about it.
class WaitingRows extends StatefulWidget {
  const WaitingRows(
    this.store,
    this.session,
    this.agent, {
    required this.draft,
    required this.live,
    super.key,
  });
  final HostStore store;
  final String session;
  final AgentModel agent;
  final Draft draft;

  /// The host answers.
  final bool live;

  /// More than these are folded, to one less.
  static const most = 3;

  /// Most words are heard sooner than this: they are not called waiting first.
  static const soon = Duration(milliseconds: 400);
  @override
  State<WaitingRows> createState() => _WaitingRowsState();
}

class _WaitingRowsState extends State<WaitingRows> {
  bool _all = false;

  /// Those that have waited long enough to say so, and those that are asked about now.
  final _said = <String>{}, _asked = <String>{};
  final _soon = <String, Timer>{};

  @override
  void dispose() {
    for (final t in _soon.values) {
      t.cancel();
    }
    super.dispose();
  }

  bool get _works => atWork(widget.agent);

  bool _isSaid(String item) {
    if (!_works || _said.contains(item)) return true;
    _soon[item] ??= Timer(WaitingRows.soon, () {
      if (mounted) setState(() => _said.add(item));
    });
    return false;
  }

  /// What no longer waits is forgotten.
  void _tidy() {
    final ids = {for (final w in widget.agent.waits) w.item.id};
    _said.retainAll(ids);
    _soon.removeWhere((id, t) {
      if (ids.contains(id)) return false;
      t.cancel();
      return true;
    });
    if (ids.length <= WaitingRows.most) _all = false;
  }

  Future<void> _do(Waiting w, Future<void> Function() f) async {
    if (!_asked.add(w.item.id)) return;
    setState(() {});
    final problem = widget.draft.problem..value = null;
    try {
      await f();
    } on Object catch (e) {
      // It was heard while the key was pressed: that is not a fault, and it is seen.
      if (e is! Failed || e.code != 'heard') problem.value = wordsOf(e);
    } finally {
      _asked.remove(w.item.id);
      if (mounted) setState(() {});
    }
  }

  void _now(Waiting w) =>
      unawaited(_do(w, () => widget.store.sayNow(widget.session, widget.agent.id, w.item.id)));
  void _take(Waiting w, {required bool edit}) => unawaited(
    _do(w, () async {
      final words = await widget.store.takeBack(widget.session, widget.agent.id, w.item.id);
      if (edit) writeAgain(widget.draft, words, w.item);
    }),
  );

  Widget _row(BuildContext context, Waiting w, {required bool written}) {
    final t = Ax.of(context), c = t.colors;
    final said = _isSaid(w.item.id), hears = widget.agent.hears;
    final can = widget.live && !_asked.contains(w.item.id);
    final words = !_works
        ? 'Not heard yet'
        : w.after || hears == Hears.after
        ? 'Waiting for the end of its turn'
        : 'Waiting';
    return Semantics(
      container: true,
      explicitChildNodes: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          PromptTile(w.item),
          if (said)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Wrap(
                alignment: WrapAlignment.end,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 2,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(right: 6),
                    child: Text(words, style: t.type.label.ink(c.ink3)),
                  ),
                  if (!w.others) ...[
                    // One that takes one thing at a time cannot hear it any sooner.
                    if (_works && w.after && hears != Hears.after)
                      AxButton(
                        label: 'Now',
                        tone: AxTone.quiet,
                        size: 24,
                        onPressed: can ? () => _now(w) : null,
                      ),
                    AxButton(
                      label: written ? 'Add to draft' : 'Edit',
                      tone: AxTone.quiet,
                      size: 24,
                      onPressed: can ? () => _take(w, edit: true) : null,
                    ),
                    AxButton(
                      label: 'Remove',
                      tone: AxTone.quiet,
                      size: 24,
                      onPressed: can ? () => _take(w, edit: false) : null,
                    ),
                  ],
                ],
              ),
            ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([widget.agent, widget.draft.text]),
    builder: (context, _) {
      _tidy();
      final waits = widget.agent.waits;
      if (waits.isEmpty) return const SizedBox.shrink();
      final t = Ax.of(context), c = t.colors;
      final written = widget.draft.text.text.trim().isNotEmpty;
      final shown = _all || waits.length <= WaitingRows.most
          ? waits
          : waits.sublist(0, WaitingRows.most - 1);
      final own = waits.where((w) => !w.others).lastOrNull;
      return SelectionContainer.disabled(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final w in shown)
              KeyedSubtree(
                key: ValueKey(w.item.id),
                child: _row(context, w, written: written),
              ),
            if (waits.length > WaitingRows.most)
              Align(
                alignment: Alignment.centerRight,
                child: Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: AxButton(
                    label: _all ? 'Show fewer' : '${waits.length - shown.length} more waiting',
                    onPressed: () => setState(() => _all = !_all),
                  ),
                ),
              ),
            // After a stop, or where nobody was there to hear it.
            if (!_works)
              Padding(
                padding: const EdgeInsets.only(top: 12),
                child: Wrap(
                  alignment: WrapAlignment.end,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  spacing: 10,
                  runSpacing: 6,
                  children: [
                    Text(
                      waits.length == 1
                          ? 'Goes with your next message'
                          : 'They go with your next message',
                      style: t.type.ui.ink(c.ink2),
                    ),
                    if (own != null)
                      AxButton(
                        label: waits.length == 1 ? 'Say it now' : 'Say them now',
                        onPressed: widget.live && !_asked.contains(own.item.id)
                            ? () => _now(own)
                            : null,
                      ),
                  ],
                ),
              ),
          ],
        ),
      );
    },
  );
}

/// Puts what was taken back into the draft; whatever is written there stays.
void writeAgain(Draft d, String words, ItemModel of) {
  final own = of.attached.isEmpty ? words : Attached.wordsOf(words);
  if (own.isNotEmpty) d.add(own);
  d.enclosed.again(of.attached);
  d.focus.requestFocus();
}

/// Whether it is in a run.
bool atWork(AgentModel a) => a.phase == AgentPhase.running || a.phase == AgentPhase.asking;
