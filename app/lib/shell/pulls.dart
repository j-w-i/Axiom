import 'dart:async';

import 'package:flutter/widgets.dart';

import '../host/proto.dart';
import '../host/pulls.dart';
import '../patterns/session_panel.dart';
import '../transcript/links.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/status.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'branches.dart';
import 'changes.dart';
import 'check.dart' show quoted;
import 'drafts.dart';
import 'link_area.dart';
import 'start.dart';

/// The pull request of the branch that is out (decision 0040). GitHub is asked when its person
/// presses, and never by itself. What others wrote there goes into the words to the agent by a press.
class PullPart extends StatefulWidget {
  const PullPart(this.changes, this.all, {required this.draft, required this.agent, super.key});
  final FolderChanges changes;
  final Changes all;
  final Draft draft;
  final String agent;

  /// Whether there can be one: the host says for good.
  static bool of(Changes c) =>
      c.repository && c.branch != null && _github.hasMatch(c.remoteUrl ?? '');
  static final _github = RegExp(
    r'^((https|ssh)://([^/@]*@)?github\.com(:\d+)?/|([^/@:]*@)?github\.com:)',
    caseSensitive: false,
  );

  @override
  State<PullPart> createState() => _PullPartState();
}

class _PullPartState extends State<PullPart> with AutomaticKeepAliveClientMixin {
  /// What is written here is there again when one has scrolled past it.
  @override
  bool get wantKeepAlive => true;

  PullLook? _look;
  String? _problem, _said;
  bool _busy = false, _asDraft = false, _folded = false;
  final _title = TextEditingController(), _body = TextEditingController();
  late final _base = TextEditingController(text: widget.all.defaultBranch ?? 'main');
  FolderChanges get _now => widget.changes;
  String get _session => _now.session.id;

  @override
  void dispose() {
    _title.dispose();
    _body.dispose();
    _base.dispose();
    super.dispose();
  }

  Future<void> _do(Future<void> Function() f) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _problem = _said = null;
    });
    try {
      await f();
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _ask() => _do(_asked);

  Future<void> _asked() async {
    final l = await _now.store.lookAtPull(_session, repository: _now.shown);
    if (!mounted) return;
    setState(() => _look = l);
    if (l.pull != null || _title.text.isNotEmpty) return;
    // What was committed last is most often what it is about. Without it, nothing is written there.
    final log = await _now.store
        .gitLog(_session, repository: _now.shown, most: 1)
        .catchError((Object _) => const <CommitInfo>[]);
    if (mounted && _title.text.isEmpty) _title.text = oneLine(log.firstOrNull?.subject ?? '', 200);
  }

  Future<void> _open() => _do(() async {
    final o = await _now.store.openPull(
      _session,
      title: _title.text.trim(),
      body: _body.text.trim(),
      base: _base.text.trim(),
      repository: _now.shown,
      draft: _asDraft,
    );
    if (!mounted) return;
    setState(() => _said = 'Opened as #${o.number}.');
    await _asked();
  });

  void _add(String words, String what) {
    widget.draft.add(words);
    setState(() => _said = '$what in your message to ${oneLine(widget.agent, 40)}. Not sent yet.');
  }

  String _of(Pull p) => 'pull request #${p.number} on GitHub';

  void _addComment(Pull p, PullComment m) {
    final who = oneLine(literal(m.author), 60);
    _add(
      '$who wrote in ${_of(p)}${m.path == null ? '' : ', on ${_place(m)}'}:\n${quoted(m.body)}',
      'The comment is',
    );
  }

  void _addChecks(Pull p) {
    final commit = p.head.isEmpty ? '' : ', of commit ${literal(cutTo(p.head, 12))}';
    _add(
      'These checks failed in ${_of(p)}$commit:\n${quoted([for (final k in p.checks)
        if (k.state == CheckState.failed) '${oneLine(literal(k.name), 200)}${k.url == null ? '' : ': ${literal(k.url!)}'}'].join('\n'))}',
      'What failed is',
    );
  }

  static String _place(PullComment m) =>
      '${oneLine(literal(m.path!), 300)}${m.line == null ? '' : ', line ${m.line}'}';

  Widget _in(Widget child, {double top = 4, double bottom = 4}) =>
      Padding(padding: EdgeInsets.fromLTRB(AxSpace.card, top, AxSpace.card, bottom), child: child);

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final t = Ax.of(context), c = t.colors, p = _look?.pull;
    final rows = [
      if (_busy)
        _in(Text('Asking GitHub', style: t.type.ui.ink(c.ink3)))
      else if (_look == null && _problem == null)
        _in(
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                'GitHub is asked only when you press, by your own gh.',
                style: t.type.ui.ink(c.ink3),
              ),
              const SizedBox(height: 8),
              AxButton(label: 'Look on GitHub', onPressed: () => unawaited(_ask())),
            ],
          ),
        ),
      if (_problem ?? _said case final w?)
        _in(
          Semantics(
            liveRegion: true,
            child: Text(visible(w), style: t.type.ui.ink(_problem != null ? c.faultText : c.ink2)),
          ),
        ),
      if (_look != null)
        if (p != null) ..._shown(t, p) else _form(t, _look!),
    ];
    final again = AxButton.icon(
      AxIcon.refresh,
      label: _look == null ? 'Look for a pull request on GitHub' : 'Look again on GitHub',
      tone: AxTone.quiet,
      size: 26,
      onPressed: _busy ? null : () => unawaited(_ask()),
    );
    void fold() => setState(() => _folded = !_folded);
    return Padding(
      padding: const EdgeInsets.only(top: 10),
      child: LinkArea(
        _now.store,
        _session,
        root: null,
        child: p != null
            ? PanelGroup(
                'Pull request #${p.number}',
                again,
                rows,
                acts: true,
                folded: _folded,
                onFold: fold,
              )
            // What is written into stands on the ground, or its fields could not be seen.
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  PanelHeading('Pull request', again, acts: true, folded: _folded, onFold: fold),
                  if (!_folded) ...rows,
                  const SizedBox(height: 6),
                ],
              ),
      ),
    );
  }

  Widget _form(AxTheme t, PullLook l) {
    final c = t.colors, ahead = widget.all.ahead;
    final base = _base.text.trim();
    final first = ahead == null
        ? 'Push the branch first.'
        : ahead > 0
        ? 'Push first: ${ahead == 1 ? '1 commit is' : '$ahead commits are'} not there yet.'
        : null;
    return _in(
      Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            '${oneLine(literal(l.branch), 80)} has none on ${oneLine(literal(l.on), 140)}.',
            style: t.type.ui.ink(c.ink3),
          ),
          const SizedBox(height: 8),
          AxField(label: 'Title of the pull request', placeholder: 'Title', controller: _title),
          const SizedBox(height: 6),
          AxField(
            label: 'What is said of the pull request',
            placeholder: 'What it does, and why',
            controller: _body,
            lines: 3,
          ),
          const SizedBox(height: 6),
          AxField(
            label: 'Branch it goes into',
            placeholder: 'Into which branch',
            controller: _base,
            mono: true,
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 12,
            runSpacing: 8,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              ListenableBuilder(
                listenable: Listenable.merge([_title, _base]),
                builder: (context, _) => AxButton(
                  label: 'Open pull request',
                  onPressed:
                      _busy ||
                          first != null ||
                          _title.text.trim().isEmpty ||
                          !branchName(_base.text.trim())
                      ? null
                      : () => unawaited(_open()),
                ),
              ),
              AxCheck(
                label: 'As a draft',
                value: _asDraft,
                onChanged: _busy ? null : (v) => setState(() => _asDraft = v),
              ),
            ],
          ),
          if (first != null || base == l.branch) ...[
            const SizedBox(height: 6),
            Text(first ?? 'It cannot go into itself.', style: t.type.small.ink(c.ink3)),
          ],
        ],
      ),
      top: 6,
      bottom: 8,
    );
  }

  List<Widget> _shown(AxTheme t, Pull p) {
    final c = t.colors;
    int n(CheckState s) => p.checks.where((k) => k.state == s).length;
    final failed = n(CheckState.failed);
    final rest = [
      if (n(CheckState.passed) case final k when k > 0) '$k passed',
      if (n(CheckState.skipped) case final k when k > 0) '$k skipped',
    ];
    return [
      _in(
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(oneLine(visible(p.title), 300), style: t.type.uiStrong.ink(c.ink1)),
                  const SizedBox(height: 2),
                  Text(
                    [
                      switch (p.state) {
                        PullState.open => p.draft ? 'Draft' : 'Open',
                        PullState.merged => 'Merged',
                        PullState.closed => 'Closed',
                        PullState.unknown => 'State not known',
                      },
                      'into ${oneLine(literal(p.base), 80)}',
                    ].join(', '),
                    style: t.type.small.ink(c.ink3),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 8),
            _Leads(p.url, 'Open', 'Open the pull request in the browser'),
          ],
        ),
        top: 6,
      ),
      if (p.conflicts && p.state == PullState.open)
        _in(
          Text(
            'It cannot go in as it is: both branches have changed the same lines.',
            style: t.type.ui.ink(c.attentionText),
          ),
        ),
      for (final k in p.checks)
        if (k.state != CheckState.passed && k.state != CheckState.skipped)
          _in(
            Row(
              children: [
                AxLamp(switch (k.state) {
                  CheckState.failed => AgentState.failed,
                  CheckState.running => AgentState.running,
                  _ => AgentState.waiting,
                }),
                const SizedBox(width: 10),
                Expanded(
                  child: Text(
                    oneLine(literal(k.name), 200),
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: t.type.ui.ink(c.ink1),
                  ),
                ),
                if (k.url case final u?)
                  _Leads(u, 'Details', 'Details of ${oneLine(literal(k.name), 80)}'),
              ],
            ),
          ),
      _in(
        Text(
          p.checks.isEmpty
              ? 'No checks.'
              : rest.isEmpty
              ? '${p.checks.length == 1 ? '1 check' : '${p.checks.length} checks'}.'
              : 'Checks: ${rest.join(', ')}.',
          style: t.type.small.ink(c.ink3),
        ),
      ),
      if (failed > 0)
        _in(
          Align(
            alignment: Alignment.centerLeft,
            child: AxButton(
              label: failed == 1
                  ? 'Add the failed check to message'
                  : 'Add $failed failed checks to message',
              onPressed: () => _addChecks(p),
            ),
          ),
        ),
      for (final m in p.comments) ...[
        const Padding(
          padding: EdgeInsets.fromLTRB(AxSpace.card, 6, AxSpace.card, 4),
          child: Hairline(),
        ),
        _in(_comment(t, p, m)),
      ],
      if (p.comments.isEmpty)
        _in(Text('No comments.', style: t.type.small.ink(c.ink3)))
      else if (p.cut)
        _in(Text('There is more on GitHub.', style: t.type.small.ink(c.ink3))),
    ];
  }

  Widget _comment(AxTheme t, Pull p, PullComment m) {
    final c = t.colors, who = oneLine(literal(m.author), 60);
    final at = DateTime.tryParse(m.at);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          [
            who,
            if (m.path != null) 'on ${_place(m)}',
            if (at != null) ago(at.millisecondsSinceEpoch ~/ 1000, DateTime.now()),
          ].join(', '),
          style: t.type.small.ink(c.ink3),
        ),
        const SizedBox(height: 2),
        Text(
          visible(m.body.trim()),
          maxLines: 12,
          overflow: TextOverflow.ellipsis,
          style: t.type.ui.ink(c.ink1),
        ),
        const SizedBox(height: 6),
        AxButton(label: 'Add to message', onPressed: () => _addComment(p, m)),
      ],
    );
  }
}

/// A key that leads out of the application: the address is shown first.
class _Leads extends StatelessWidget {
  const _Leads(this.url, this.words, this.label);
  final String url, words, label;
  @override
  Widget build(BuildContext context) {
    final to = linkOf(url, words), scope = LinkScope.maybeOf(context);
    if (to == null || scope == null) return const SizedBox.shrink();
    return Semantics(
      hint: label,
      child: AxButton(
        label: words,
        tone: AxTone.quiet,
        size: 26,
        onPressed: () {
          final box = context.findRenderObject()! as RenderBox;
          scope.onLink(to, box.localToGlobal(Offset.zero) & box.size);
        },
      ),
    );
  }
}
