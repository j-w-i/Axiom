import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/git.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/overlay.dart';
import '../ui/tokens.dart';
import 'start.dart';

/// What git would not take for the name of a new branch, before it is asked.
bool branchName(String s) =>
    RegExp(r'^[A-Za-z0-9_][\w./-]*$', unicode: true).hasMatch(s) &&
    s.length <= 200 &&
    s != 'HEAD' &&
    !s.contains('..') &&
    !s.contains('//') &&
    !s.contains('/.') &&
    !s.endsWith('/') &&
    !s.endsWith('.') &&
    !s.endsWith('.lock');

/// Which branch is wanted: one there is, by its whole name, or a new one of what was written.
typedef Wanted = ({String name, bool fresh});

/// How long ago, in the shortest words. [at]: in seconds.
String ago(int at, DateTime now) {
  final d = now.difference(DateTime.fromMillisecondsSinceEpoch(at * 1000));
  return switch (d) {
    _ when at <= 0 => '',
    _ when d.inMinutes < 1 => 'now',
    _ when d.inHours < 1 => '${d.inMinutes} min',
    _ when d.inDays < 1 => '${d.inHours} h',
    _ when d.inDays < 60 => '${d.inDays} d',
    _ when d.inDays < 730 => '${d.inDays ~/ 30} mo',
    _ => '${d.inDays ~/ 365} y',
  };
}

/// The branch that is out, as a key: it opens those there are, a field that finds one or names a new
/// one, and asks the remote what it has.
class BranchKey extends StatelessWidget {
  const BranchKey(
    this.name, {
    required this.branches,
    required this.onWanted,
    super.key,
    this.onFetch,
  });

  /// What is out.
  final String name;

  /// Asked for each time it is opened.
  final Future<List<Branch>> Function() branches;

  /// Null while git is at work.
  final ValueChanged<Wanted>? onWanted;

  /// Null where there is no remote.
  final Future<void> Function()? onFetch;

  @override
  Widget build(BuildContext context) {
    final shown = oneLine(literal(name), 80);
    return AxPopover(
      width: 320,
      anchor: (context, open, toggle) => ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 160),
        child: AxChip(
          label: 'Branch: $shown',
          words: shown,
          icon: AxIcon.branch,
          open: open,
          onPressed: toggle,
        ),
      ),
      panel: (context, close) => _Branches(
        branches,
        onWanted: onWanted == null
            ? null
            : (w) {
                close();
                onWanted!(w);
              },
        onFetch: onFetch,
      ),
    );
  }
}

class _Branches extends StatefulWidget {
  const _Branches(this.ask, {required this.onWanted, required this.onFetch});
  final Future<List<Branch>> Function() ask;
  final ValueChanged<Wanted>? onWanted;
  final Future<void> Function()? onFetch;
  @override
  State<_Branches> createState() => _BranchesState();
}

class _BranchesState extends State<_Branches> {
  final _words = TextEditingController(), _field = FocusNode(debugLabel: 'find a branch');
  final _list = FocusScopeNode(debugLabel: 'branches');
  List<Branch>? _all;
  String? _problem;
  bool _fetching = false;

  /// More than this are found by their name.
  static const most = 30;

  @override
  void initState() {
    super.initState();
    _words.addListener(() => setState(() {}));
    unawaited(_look());
  }

  @override
  void dispose() {
    _words.dispose();
    _field.dispose();
    _list.dispose();
    super.dispose();
  }

  Future<void> _look() async {
    try {
      final all = await widget.ask();
      if (mounted) setState(() => _all = all);
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    }
  }

  Future<void> _fetch() async {
    setState(() {
      _fetching = true;
      _problem = null;
    });
    try {
      await widget.onFetch!();
      await _look();
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    } finally {
      if (mounted) setState(() => _fetching = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, now = DateTime.now();
    final said = _words.text.trim(), all = _all ?? const <Branch>[];
    final words = said.toLowerCase().split(' ').where((w) => w.isNotEmpty).toList();
    final here = {
      for (final b in all)
        if (!b.remote) b.name,
    };
    final fit = [
      for (final b in all)
        // One of a remote's that is here already is that one.
        if ((!b.remote || !here.contains(b.name.substring(b.name.indexOf('/') + 1))) &&
            words.every(b.name.toLowerCase().contains))
          b,
    ];
    final shown = fit.take(most).toList();
    final fresh = branchName(said) && !here.contains(said);
    void wanted(Wanted w) => widget.onWanted?.call(w);
    AxMenuItem<Wanted> item(Branch b) => AxMenuItem(
      (name: b.name, fresh: false),
      oneLine(literal(b.name), 60),
      detail: ago(b.at, now),
      enabled: widget.onWanted != null && !b.current,
      why: b.current ? 'is out' : 'git is at work',
    );
    final mine = [
      for (final b in shown)
        if (!b.remote) item(b),
    ];
    final theirs = [
      for (final b in shown)
        if (b.remote) item(b),
    ];
    final current = all.where((b) => b.current && !b.remote).firstOrNull;
    Widget heading(String s) => Padding(
      padding: const EdgeInsets.fromLTRB(AxSpace.row, 8, AxSpace.row, 2),
      child: Semantics(header: true, child: Text(s, style: t.type.smallStrong.ink(c.ink3))),
    );
    // Enter takes the first that is shown: one there is before a new one.
    void enter() {
      if (widget.onWanted == null || said.isEmpty) return;
      final first = shown.where((b) => !b.current).firstOrNull;
      if (shown.where((b) => b.name == said).firstOrNull case final same?) {
        if (!same.current) wanted((name: said, fresh: false));
      } else if (first != null) {
        wanted((name: first.name, fresh: false));
      } else if (fresh) {
        wanted((name: said, fresh: true));
      }
    }

    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        CallbackShortcuts(
          bindings: {const SingleActivator(LogicalKeyboardKey.arrowDown): () => _field.nextFocus()},
          child: AxField(
            label: 'Find a branch, or name a new one',
            placeholder: 'Find a branch, or name a new one',
            controller: _words,
            focusNode: _field,
            autofocus: true,
            mono: said.isNotEmpty,
            leading: AxGlyph(AxIcon.search, color: c.ink3),
            onSubmitted: (_) => enter(),
          ),
        ),
        if (_problem case final p?)
          Padding(
            padding: const EdgeInsets.fromLTRB(AxSpace.row, 8, AxSpace.row, 4),
            child: Semantics(
              liveRegion: true,
              child: Text(visible(p), style: t.type.small.ink(c.faultText)),
            ),
          )
        else if (_all == null)
          Padding(
            padding: const EdgeInsets.fromLTRB(AxSpace.row, 8, AxSpace.row, 4),
            child: Text('Loading', style: t.type.small.ink(c.ink3)),
          ),
        if (mine.isNotEmpty) ...[
          heading('Here'),
          AxMenu<Wanted>(
            label: 'Branches here',
            takes: false,
            items: mine,
            value: current == null ? null : (name: current.name, fresh: false),
            onChosen: wanted,
          ),
        ],
        if (theirs.isNotEmpty) ...[
          heading('At the remote'),
          AxMenu<Wanted>(
            label: 'Branches at the remote',
            takes: false,
            items: theirs,
            onChosen: wanted,
          ),
        ],
        if (fresh)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: AxMenu<Wanted>(
              label: 'A new branch',
              takes: false,
              items: [
                AxMenuItem(
                  (name: said, fresh: true),
                  'New branch ${oneLine(literal(said), 60)}',
                  icon: AxIcon.plus,
                  enabled: widget.onWanted != null,
                  why: 'git is at work',
                ),
              ],
              onChosen: wanted,
            ),
          ),
        if (_all != null && (fit.length > shown.length || fit.isEmpty))
          Padding(
            padding: const EdgeInsets.fromLTRB(AxSpace.row, 6, AxSpace.row, 4),
            child: Text(
              fit.isEmpty
                  ? (fresh ? 'No branch of that name yet' : 'None fits')
                  : '${fit.length - shown.length} more',
              style: t.type.small.ink(c.ink3),
            ),
          ),
        if (widget.onFetch != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(4, 8, 4, 2),
            child: Row(
              children: [
                Expanded(
                  child: Padding(
                    padding: const EdgeInsets.only(left: 6),
                    child: Text(
                      'As of the last fetch',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: t.type.small.ink(c.ink3),
                    ),
                  ),
                ),
                AxButton(
                  label: _fetching ? 'Fetching' : 'Fetch',
                  onPressed: _fetching || widget.onWanted == null
                      ? null
                      : () => unawaited(_fetch()),
                ),
              ],
            ),
          ),
      ],
    );
  }
}
