import 'dart:async';

import 'package:flutter/widgets.dart';

import '../host/deed.dart';
import '../host/host_store.dart';
import '../host/session_model.dart';
import '../patterns/session_panel.dart';
import '../transcript/safe_text.dart';
import '../transcript/transcript_view.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'folder.dart';
import 'start.dart';

/// What was allowed in a session and why, the last first; folded until asked for.
class AllowedPart extends StatefulWidget {
  const AllowedPart(this.store, this.session, {super.key});
  final HostStore store;
  final SessionModel session;
  @override
  State<AllowedPart> createState() => _AllowedPartState();
}

class _AllowedPartState extends State<AllowedPart> {
  static const _page = 50;
  bool _folded = true, _busy = false, _more = false;
  List<Deed> _all = const [];
  String? _problem;
  int? _open;

  Future<void> _look({bool more = false}) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _problem = null;
    });
    try {
      final next = await widget.store.allowed(
        widget.session.id,
        before: more ? _all.lastOrNull?.seq : null,
        most: _page,
      );
      if (!mounted) return;
      setState(() {
        _all = [if (more) ..._all, ...next];
        _more = next.length == _page;
      });
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  static String _two(int n) => n < 10 ? '0$n' : '$n';
  String _when(int at) {
    final d = DateTime.fromMillisecondsSinceEpoch(at), now = DateTime.now();
    final time = '${_two(d.hour)}:${_two(d.minute)}';
    final today = d.year == now.year && d.month == now.month && d.day == now.day;
    return today ? time : '${d.year}-${_two(d.month)}-${_two(d.day)} $time';
  }

  String _who(Deed d) => d.chain.isEmpty
      ? 'You'
      : [for (final a in d.chain) widget.session.agents[a]?.name ?? 'an agent'].join(', then ');

  static AxIcon _icon(String tool) => switch (tool) {
    final t when t.startsWith('harness/') => AxIcon.play,
    'copy' => AxIcon.file,
    'agent' => AxIcon.delegate,
    final t when t.startsWith('git') => AxIcon.branch,
    final t => ToolRow.iconOf(t.substring(t.lastIndexOf('/') + 1)),
  };

  Widget _row(AxTheme t, Deed d) {
    final c = t.colors, open = _open == d.seq;
    final subject = oneLine(literal(cutTo(d.subject, 400)), 200);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        PanelPress(
          label: '$subject. ${d.why}. ${_who(d)}, ${_when(d.at)}',
          onPressed: () => setState(() => _open = open ? null : d.seq),
          child: Padding(
            padding: const EdgeInsets.fromLTRB(AxSpace.card, 5, AxSpace.card, 5),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Padding(
                  padding: const EdgeInsets.only(top: 1),
                  child: AxGlyph(_icon(d.tool), color: c.ink3),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        subject,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: t.type.codeSmall.ink(c.ink1),
                      ),
                      Text(
                        '${d.why} · ${_who(d)} · ${_when(d.at)}',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: t.type.small.ink(c.ink3),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
        if (open)
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 0, 10, 8),
            child: Surface(
              c.block,
              radius: AxRadius.block,
              child: Padding(
                padding: const EdgeInsets.all(AxSpace.row),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(literal(cutTo(d.subject, 20000)), style: t.type.codeSmall.ink(c.ink1)),
                    const SizedBox(height: 6),
                    Text(
                      [
                        '${d.why}, for ${_who(d)}.',
                        if (d.held case final h?) 'It ran ${visible(d.tool)}, $h.',
                        'Entry ${d.seq} of the record.',
                      ].join(' '),
                      style: t.type.small.ink(c.ink3),
                    ),
                  ],
                ),
              ),
            ),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    Widget words(String s, {bool failed = false}) => Padding(
      padding: const EdgeInsets.fromLTRB(AxSpace.card, 4, AxSpace.card, 4),
      child: Semantics(
        liveRegion: true,
        child: Text(s, style: t.type.small.ink(failed ? c.faultText : c.ink3)),
      ),
    );
    return Padding(
      padding: const EdgeInsets.only(top: 10),
      child: PanelGroup(
        'What was allowed',
        null,
        folded: _folded,
        onFold: () {
          setState(() => _folded = !_folded);
          // Looked at anew each time: agents have gone on.
          if (!_folded) unawaited(_look());
        },
        [
          if (_problem case final p?) words(visible(p), failed: true),
          if (_all.isEmpty && _problem == null)
            words(_busy ? 'Looking' : 'Nothing needed a word here yet.'),
          for (final d in _all) _row(t, d),
          if (_more)
            Padding(
              padding: const EdgeInsets.fromLTRB(AxSpace.card, 2, AxSpace.card, 4),
              child: Align(
                alignment: Alignment.centerLeft,
                child: AxButton(
                  label: 'Show earlier',
                  tone: AxTone.quiet,
                  onPressed: _busy ? null : () => unawaited(_look(more: true)),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
