import 'dart:async';
import 'dart:math';

import 'package:flutter/widgets.dart';

import '../host/git.dart';
import '../host/host_store.dart';
import '../host/proto.dart';
import '../host/session_model.dart';
import '../patterns/model_name.dart';
import '../patterns/models.dart';
import '../patterns/session_panel.dart';
import '../patterns/transcript_parts.dart';
import '../transcript/safe_text.dart';
import '../ui/commands.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/keymap.dart';
import '../ui/overlay.dart';
import '../ui/prefs.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'branches.dart';
import 'check.dart';
import 'drafts.dart';
import 'find_in_diff.dart';
import 'pulls.dart';
import 'remarks.dart';
import 'start.dart';
import 'texts.dart';

/// What has been changed in the session's folder since its last commit. Looked at when it is shown,
/// when a run ends while it is, and when its person asks.
class FolderChanges extends ChangeNotifier {
  FolderChanges(this.store, this.session) {
    session.addListener(_changed);
    _running = _atWork;
  }
  final HostStore store;
  final SessionModel session;

  Changes? all;
  List<(Changed, FileDiff)> files = const [];

  /// Which repository of the folder was chosen, and what it is compared with: the last commit if
  /// null.
  String? repository, against;

  /// Which repository is shown, and what is done is done in: the one that was chosen, or the one
  /// the host took where none was.
  String? get shown => repository ?? all?.shown;
  bool base = false;

  void compare({String? repository, String? against, bool base = false}) {
    this.repository = repository ?? this.repository;
    this.against = against;
    this.base = base;
    opened.clear();
    unawaited(look());
  }

  /// The files whose change is read.
  final opened = <String>{};
  bool get reads =>
      !folded && files.any((f) => opened.contains(f.$1.path) && f.$2.lines.isNotEmpty);

  /// Only how much has changed is shown.
  bool folded = false;
  void fold() {
    folded = !folded;
    notifyListeners();
  }

  void toggle(String path) {
    opened.contains(path) ? opened.remove(path) : opened.add(path);
    notifyListeners();
  }

  void closeAll() {
    opened.clear();
    notifyListeners();
  }

  String? problem;
  bool looking = false;
  bool _again = false, _gone = false;
  int _running = 0;

  int get _atWork => session.agents.values
      .where((a) => a.phase == AgentPhase.running || a.phase == AgentPhase.asking)
      .length;

  void _changed() {
    final now = _atWork;
    if (now < _running && hasListeners && all != null) unawaited(look());
    _running = now;
  }

  Future<void> lookOnce() => all == null && !looking ? look() : Future.value();

  Future<void> look() async {
    if (looking) {
      _again = true;
      return;
    }
    looking = true;
    _tell();
    try {
      do {
        _again = false;
        final c = await store.changes(
          session.id,
          repository: repository,
          against: against,
          base: base,
        );
        all = c;
        final read = {for (final f in readDiffs(c.diff, most: 600)) f.path: f};
        files = [for (final f in c.files) (f, read[f.path] ?? FileDiff(f.path))];
        problem = null;
      } while (_again);
    } on Object catch (e) {
      problem = wordsOf(e);
    } finally {
      looking = false;
      _tell();
    }
  }

  // Not while it is built that somebody begins to look.
  void _tell() => scheduleMicrotask(() {
    if (!_gone) notifyListeners();
  });

  @override
  void dispose() {
    _gone = true;
    session.removeListener(_changed);
    super.dispose();
  }
}

class ChangesView extends StatefulWidget {
  const ChangesView(
    this.changes, {
    required this.agent,
    required this.draft,
    super.key,
    this.lead = const [],
    this.tail = const [],
    this.onRead,
    this.of,
    this.onCheck,
    this.onAgent,
  });

  /// The identifier of the agent the panel stands beside; has another look over what has changed;
  /// and shows an agent.
  final String? of;
  final VoidCallback? onCheck;
  final ValueChanged<String>? onAgent;

  /// What stands over it in the panel, and under it.
  final List<Widget> lead, tail;

  /// A file is to be read, by its path in the folder.
  final ValueChanged<String>? onRead;
  final FolderChanges changes;

  /// Who is told of what is said about a line, and where that is written.
  final String agent;
  final Draft draft;
  @override
  State<ChangesView> createState() => _ChangesViewState();
}

class _ChangesViewState extends State<ChangesView>
    with _Remarks<ChangesView>, _Finds<ChangesView>, _Checked<ChangesView> {
  @override
  late final find = FindInDiff(
    isOpen: (p) => !_now.folded && _now.opened.contains(p),
    setOpen: (p, {required open}) {
      if (open && _now.folded) _now.fold();
      if (_now.opened.contains(p) != open) _now.toggle(p);
    },
    at: (p) => (_scroll, _now.files.indexWhere((f) => f.$1.path == p) * _Remarks._rowHeight),
  );

  Object? _searched;

  /// What is searched is what is shown.
  void _search(DiffShape shape) {
    final now = (_now.files, shape.space);
    if (now == _searched) return;
    _searched = now;
    final whole = _now.all?.whole ?? true;
    scheduleMicrotask(() {
      if (mounted) find.take([for (final f in now.$1) f.$2], whole: whole, space: now.$2);
    });
  }

  @override
  (String, Draft) get told => (widget.agent, widget.draft);

  @override
  String get checkedIn => _now.shown ?? '';
  @override
  ValueChanged<String>? get showsAgent => widget.onAgent;
  @override
  void openFor(String path) {
    if (_now.folded) _now.fold();
    if (!_now.opened.contains(path)) _now.toggle(path);
  }

  @override
  double before(String path) =>
      max(0, _now.files.indexWhere((f) => f.$1.path == path)) * _Remarks._rowHeight;
  @override
  List<DiffLine> linesOf(String path) =>
      _now.files.where((f) => f.$1.path == path).firstOrNull?.$2.lines ?? const [];

  @override
  void initState() {
    super.initState();
    follow(widget.changes.session, widget.of);
    widget.changes.addListener(_settle);
    scheduleMicrotask(_settle);
    unawaited(widget.changes.lookOnce());
  }

  List<(Changed, FileDiff)>? _settled;

  /// The folder was looked at again: what is said about lines is where they are now.
  void _settle() {
    if (!mounted) return;
    final files = _now.files;
    if (identical(files, _settled) || _now.all == null) return;
    _settled = files;
    final by = {for (final (f, d) in files) f.path: (d.lines, f.digest)};
    _remarks.settle((path) => by[path]);
  }

  /// Files a person has taken out of what is committed.
  final _left = <String>{};
  final _message = TextEditingController(), _branch = TextEditingController();
  final _name = TextEditingController(), _email = TextEditingController();
  bool _busy = false, _onto = false, _who = false;
  String? _said, _failed;
  List<Branch> _branches = const [];
  final _branchFocus = FocusNode(debugLabel: 'new branch');

  @override
  void dispose() {
    widget.changes.removeListener(_settle);
    _message.dispose();
    _branch.dispose();
    _branchFocus.dispose();
    _scroll.dispose();
    _name.dispose();
    _email.dispose();
    super.dispose();
  }

  FolderChanges get _now => widget.changes;

  Future<void> _git(String what, Future<String> Function() f) async {
    setState(() {
      _busy = true;
      _said = null;
      _failed = null;
    });
    try {
      try {
        final words = await f();
        if (mounted) setState(() => _said = words);
      } on Object catch (e) {
        if (mounted) setState(() => _failed = '$what: ${wordsOf(e)}');
      }
      // Also after what went wrong: what is shown is what there is.
      await _now.look();
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Another branch, or a new one, is to be out.
  Future<void> _switch(Wanted w) => _git('The branch was not changed', () async {
    final s = await _now.store.switchBranch(
      _now.session.id,
      w.name,
      repository: _now.shown,
      create: w.fresh,
    );
    return '${_upper(s.said)}.';
  });

  @override
  final _scroll = ScrollController();

  /// To the field for a new branch, which stands under all files.
  Future<void> _toBranch() async {
    // How long a list is that is not built is a guess until its end is.
    for (var i = 0; i < 8 && mounted && _branchFocus.context == null; i++) {
      if (_scroll.hasClients) _scroll.jumpTo(_scroll.position.maxScrollExtent);
      await WidgetsBinding.instance.endOfFrame;
    }
    final at = _branchFocus.context;
    if (!mounted || at == null || !at.mounted) return;
    _branchFocus.requestFocus();
    await Scrollable.ensureVisible(at);
  }

  /// The branches there are now: one may have been made since.
  Future<List<Branch>> _askBranches() async {
    final of = _now.shown;
    final all = await _now.store.gitBranches(_now.session.id, repository: of);
    if (mounted && of == _now.shown) setState(() => _branches = all);
    return all;
  }

  /// What was suggested, for which chosen files, and what stood in the box before it.
  Suggested? _suggested;
  String _before = '';
  bool _asking = false;
  String? _notSuggested;

  /// A message for the chosen files, from the model its person chose for short texts. It goes into
  /// the box to be changed; what was written there can be had back.
  Future<void> _suggest(List<Changed> chosen) async {
    setState(() {
      _asking = true;
      _notSuggested = null;
    });
    final of = (_now, _now.shown);
    try {
      final s = await _now.store.suggest(_now.session.id, [
        for (final f in chosen) (f.path, f.digest),
      ], repository: _now.shown);
      // Another repository is shown by now: this is not about it.
      if (!mounted || of != (_now, _now.shown)) return;
      setState(() {
        _suggested = s;
        // What was written while it was asked is kept as well.
        _before = _message.text;
        _message.text = s.message;
      });
    } on Object catch (e) {
      if (mounted) setState(() => _notSuggested = 'Nothing suggested: ${wordsOf(e)}');
    } finally {
      if (mounted) setState(() => _asking = false);
    }
  }

  /// Who wrote the message, from what, and what it was not shown.
  Widget _suggestion(AxTheme t) {
    final c = t.colors, s = _suggested!;
    final left = s.left.length;
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: Wrap(
        spacing: 8,
        runSpacing: 4,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          Semantics(
            liveRegion: true,
            child: Text(
              [
                'Written by ${modelName(s.to.model)} through ${textsGoTo(s.to)}.',
                if (!s.whole) 'The diff was too long: it saw only the first of it.',
                if (left > 0)
                  'Not sent: ${[for (final l in s.left.take(3)) '${literal(l.path)} (${visible(l.why)})'].join(', ')}'
                      '${left > 3 ? ', and ${left - 3} more' : ''}.',
              ].join(' '),
              style: t.type.small.ink(c.ink3),
            ),
          ),
          if (_before.trim().isNotEmpty)
            AxButton(
              label: 'Put mine back',
              tone: AxTone.quiet,
              onPressed: () => setState(() {
                _message.text = _before;
                _suggested = null;
              }),
            ),
        ],
      ),
    );
  }

  bool _can(Changed f) => f.digest != null || f.what == 'removed';

  Future<void> _commit(Changes all, List<Changed> chosen) async {
    final branch = _branch.text.trim();
    final onDefault =
        branch.isEmpty && all.defaultBranch != null && all.branch == all.defaultBranch;
    if (onDefault && !_onto) {
      setState(() => _onto = true);
      return;
    }
    final who = _who && _name.text.trim().isNotEmpty
        ? (_name.text.trim(), _email.text.trim())
        : null;
    final message = _message.text, named = _branch.text;
    await _git('Nothing was committed', () async {
      final done = await _now.store.commit(
        _now.session.id,
        [for (final f in chosen) (f.path, f.digest)],
        message,
        repository: _now.shown,
        branch: branch.isEmpty ? null : branch,
        ontoDefault: onDefault,
        author: who,
      );
      if (mounted) {
        // What was written meanwhile is for the next one.
        if (_message.text == message) _message.clear();
        if (_branch.text == named) _branch.clear();
        _suggested = null;
        _onto = false;
        _left.clear();
      }
      return [
        'Committed ${done.commit.id.substring(0, done.commit.id.length.clamp(0, 8))}'
            '${done.branch == null ? '' : ' on ${done.branch}'}.',
        if (done.hooks) 'The repository\'s hooks did not run.',
        if (done.unsigned) 'It is not signed, though your git signs commits.',
        if (done.changed.isNotEmpty) 'Changed while git read them: ${done.changed.join(', ')}.',
      ].join(' ');
    });
    if (_failed?.contains('who commits') ?? false) setState(() => _who = true);
  }

  @override
  void didUpdateWidget(ChangesView old) {
    super.didUpdateWidget(old);
    follow(widget.changes.session, widget.of);
    // The session was made again under its name: what it changed is looked at again.
    if (!identical(old.changes, widget.changes)) {
      old.changes.removeListener(_settle);
      widget.changes.addListener(_settle);
      unawaited(widget.changes.lookOnce());
    }
    if (!identical(old.changes, widget.changes) || !identical(old.draft, widget.draft)) {
      _settled = null;
      scheduleMicrotask(_settle);
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([widget.changes, _remarks, find, ...checking]),
    builder: (context, _) => _build(context),
  );

  /// The repository, what it is compared with, and how it stands beside its remote.
  Widget _bar(AxTheme t, Changes all) {
    final c = t.colors, now = _now;
    final apart = [
      if (all.ahead case final a? when a > 0) '$a to push',
      if (all.behind case final b? when b > 0) '$b to pull',
    ];
    final compare = <AxMenuItem<(String?, bool)>>[
      const AxMenuItem((null, false), 'Since the last commit'),
      for (final b in _branches.take(30)) ...[
        AxMenuItem((b.name, false), 'Since ${oneLine(literal(b.name), 60)}'),
        AxMenuItem((b.name, true), 'Since where ${oneLine(literal(b.name), 60)} parted'),
      ],
    ];
    return Padding(
      padding: const EdgeInsets.fromLTRB(AxSpace.card, 0, 9, 8),
      child: Wrap(
        spacing: 6,
        runSpacing: 6,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          if (all.repositories.length > 1)
            AxSelect<String>(
              label: 'Repository',
              quiet: true,
              items: [
                for (final r in all.repositories)
                  AxMenuItem(r, r.isEmpty ? 'This folder' : oneLine(literal(r), 60)),
              ],
              value: now.shown ?? all.repositories.first,
              onChanged: (r) {
                // Nothing that was said of the other one is said of this.
                setState(() {
                  _branches = const [];
                  _said = _failed = null;
                });
                now.compare(repository: r);
              },
            ),
          if (all.branch case final b? when all.repository)
            BranchKey(
              b,
              branches: _askBranches,
              onWanted: _busy ? null : (w) => unawaited(_switch(w)),
              onFetch: all.remote == null
                  ? null
                  : () async {
                      await now.store.fetch(now.session.id, repository: now.shown);
                      await now.look();
                    },
            ),
          if (all.repository)
            AxPopover(
              width: 280,
              anchor: (context, open, toggle) => AxChip(
                label: 'Compare: ${all.against ?? 'since the last commit'}',
                words: all.against == null
                    ? 'Since the last commit'
                    : 'Since ${oneLine(literal(all.against!), 40)}',
                open: open,
                onPressed: () {
                  // Each time: one may have been made since.
                  if (!open) unawaited(_askBranches().then((_) {}, onError: (Object _) {}));
                  toggle();
                },
              ),
              panel: (context, close) => AxMenu<(String?, bool)>(
                label: 'Compare with',
                items: compare,
                value: (now.against, now.base),
                onChosen: (v) {
                  close();
                  now.compare(against: v.$1, base: v.$2);
                },
              ),
            ),
          if (all.upstream case final u?)
            Text(
              apart.isEmpty
                  ? 'Even with ${oneLine(literal(u), 40)}'
                  : '${apart.join(', ')} (${oneLine(literal(u), 40)}, as of the last fetch)',
              style: t.type.small.ink(c.ink3),
            ),
          if (all.remote != null) ...[
            AxButton(
              label: 'Pull',
              tone: AxTone.quiet,
              onPressed: _busy
                  ? null
                  : () => unawaited(
                      _git(
                        'Not pulled',
                        () => now.store.pull(now.session.id, repository: now.shown),
                      ),
                    ),
            ),
            AxButton(
              label: 'Push',
              tone: AxTone.quiet,
              onPressed: _busy || (all.ahead ?? 1) == 0
                  ? null
                  : () => unawaited(
                      _git(
                        'Not pushed',
                        () => now.store.push(now.session.id, repository: now.shown),
                      ),
                    ),
            ),
          ],
          if (widget.onCheck case final f? when now.files.isNotEmpty)
            AxButton(label: 'Have it checked', tone: AxTone.quiet, onPressed: f),
          if ((_failed ?? _said) case final w?)
            Semantics(
              liveRegion: true,
              child: Text(
                visible(w),
                style: t.type.small.ink(_failed != null ? c.faultText : c.ink2),
              ),
            ),
          // What stands in the way of another branch can go onto one of its own.
          if (_failed?.contains('would be lost') ?? false)
            AxButton(label: 'Commit them on a new branch', onPressed: () => unawaited(_toBranch())),
        ],
      ),
    );
  }

  /// What is chosen goes in with a message: on a new branch if one is named.
  Widget _commitBox(AxTheme t, Changes all, List<Changed> chosen) {
    final c = t.colors;
    final branch = all.branch ?? '';
    return Padding(
      padding: const EdgeInsets.fromLTRB(4, 10, 0, 4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AxField(
            label: 'Commit message',
            placeholder: 'What this changes, and why',
            controller: _message,
            lines: 3,
          ),
          const SizedBox(height: 6),
          if (_suggested != null) _suggestion(t),
          if (_notSuggested case final w?)
            Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: Semantics(
                liveRegion: true,
                child: Text(visible(w), style: t.type.small.ink(c.faultText)),
              ),
            ),
          if (_who) ...[
            Text(
              'Git does not say who you are. It is kept with this commit only.',
              style: t.type.small.ink(c.ink3),
            ),
            const SizedBox(height: 4),
            Row(
              children: [
                Expanded(
                  child: AxField(label: 'Your name', placeholder: 'Your name', controller: _name),
                ),
                const SizedBox(width: 6),
                Expanded(
                  child: AxField(
                    label: 'Your email',
                    placeholder: 'Your email',
                    controller: _email,
                  ),
                ),
              ],
            ),
            const SizedBox(height: 6),
          ],
          Row(
            children: [
              Expanded(
                child: AxField(
                  label: 'New branch',
                  placeholder: branch.isEmpty
                      ? 'New branch, if wanted'
                      : 'On $branch, or a new branch',
                  controller: _branch,
                  focusNode: _branchFocus,
                  mono: true,
                ),
              ),
              const SizedBox(width: 6),
              // Only once its person has chosen who writes them.
              if (_now.store.texts != null) ...[
                OnCommand(
                  Command.suggest,
                  _busy || _asking || chosen.isEmpty ? null : () => unawaited(_suggest(chosen)),
                  child: AxButton.icon(
                    AxIcon.edit,
                    label: _asking ? 'Asking for a message' : 'Suggest a message',
                    shortcut: Keymap.of(context).labelOf(Command.suggest),
                    onPressed: _busy || _asking || chosen.isEmpty
                        ? null
                        : () => unawaited(_suggest(chosen)),
                  ),
                ),
                const SizedBox(width: 6),
              ],
              ListenableBuilder(
                listenable: _message,
                builder: (context, _) => AxButton(
                  label: chosen.length == 1 ? 'Commit 1 file' : 'Commit ${chosen.length} files',
                  tone: AxTone.primary,
                  onPressed: _busy || _asking || chosen.isEmpty || _message.text.trim().isEmpty
                      ? null
                      : () => unawaited(_commit(all, chosen)),
                ),
              ),
            ],
          ),
          if (_onto)
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Wrap(
                spacing: 8,
                runSpacing: 6,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Text(
                    '$branch is the repository\'s own branch. Commit to it?',
                    style: t.type.ui.ink(c.ink1),
                  ),
                  AxButton(
                    label: 'Commit to $branch',
                    onPressed: _busy ? null : () => unawaited(_commit(all, chosen)),
                  ),
                  AxButton(label: 'Cancel', onPressed: () => setState(() => _onto = false)),
                ],
              ),
            ),
          if (all.hooks)
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Text(
                'This repository has hooks. Axiom does not run them: what they check is not checked.',
                style: t.type.small.ink(c.attentionText),
              ),
            ),
        ],
      ),
    );
  }

  Widget _build(BuildContext context) {
    final now = widget.changes;
    _search(diffShape(context));
    if (now.all != null) {
      _review(_scroll, (path) => now.files.indexWhere((f) => f.$1.path == path), (path) {
        if (now.folded) now.fold();
        if (!now.opened.contains(path) && now.files.any((f) => f.$1.path == path)) now.toggle(path);
      });
    }
    final all = now.all, problem = now.problem, files = now.files, looking = now.looking;
    final t = Ax.of(context), c = t.colors;
    final words = all == null
        ? (problem ?? 'Loading')
        : !all.repository
        ? 'The folder is not a git repository, so what has changed in it is not known.'
        : files.isEmpty
        ? 'Nothing has changed since the last commit.'
        : null;
    final n = words == null ? files.length : 0, shown = now.folded ? 0 : n;
    final head = <Widget>[
      ...widget.lead,
      if (all != null) ...checked(),
      PanelHeading(
        switch (n) {
          0 => 'Changed files',
          1 => '1 changed file',
          _ => '$n changed files',
        },
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (n > 0)
              ChangedBy(
                files.fold(0, (n, f) => n + f.$2.added),
                files.fold(0, (n, f) => n + f.$2.removed),
              ),
            const SizedBox(width: 2),
            if (n > 0) ...[findKey, DiffMenu(onClose: now.opened.isEmpty ? null : now.closeAll)],
            AxButton.icon(
              AxIcon.refresh,
              label: 'Refresh',
              tone: AxTone.quiet,
              size: 26,
              onPressed: looking ? null : () => unawaited(now.look()),
            ),
          ],
        ),
        acts: true,
        folded: now.folded,
        onFold: now.fold,
      ),
      if (all != null && (all.repository || all.repositories.length > 1) && !now.folded)
        _bar(t, all),
      if (problem != null && all != null)
        Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.card, 0, AxSpace.card, 8),
          child: Text(visible(problem), style: t.type.ui.ink(c.faultText)),
        ),
      if (words != null && !now.folded)
        Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.card, 2, AxSpace.card, 12),
          child: Text(
            visible(words),
            style: t.type.ui.ink(problem != null && all == null ? c.faultText : c.ink3),
          ),
        ),
      if (all != null && !now.folded) ..._strays(files.map((f) => f.$2)),
    ];
    final more = words == null && !all!.whole && !now.folded ? 1 : 0;
    final commits = all != null && all.repository && all.against == null && n > 0 && !now.folded;
    final chosen = [
      for (final f in files)
        if (_can(f.$1) && !_left.contains(f.$1.path)) f.$1,
    ];
    final tail = [
      if (commits) _commitBox(t, all, chosen),
      if (all != null && PullPart.of(all))
        PullPart(
          now,
          all,
          draft: widget.draft,
          agent: widget.agent,
          key: ValueKey((now.session.id, now.shown ?? '', all.branch, 'pull')),
        ),
      if (all?.repository ?? false)
        GitHistory(now, key: ValueKey((now.session.id, now.shown ?? ''))),
      if (widget.tail.isNotEmpty) const SizedBox(height: 10),
      ...widget.tail,
    ];
    return finding(
      ListView.builder(
        controller: _scroll,
        padding: const EdgeInsets.fromLTRB(8, 0, AxSpace.edge, AxSpace.edge),
        itemCount: head.length + shown + more + tail.length,
        itemBuilder: (context, i) => i < head.length
            ? head[i]
            : i < head.length + shown
            ? _file(files[i - head.length], i - head.length, n)
            : i < head.length + shown + more
            ? Padding(
                padding: const EdgeInsets.fromLTRB(AxSpace.card, 10, AxSpace.card, 0),
                child: Text(
                  'There is more than can be shown here.',
                  style: t.type.label.ink(c.ink3),
                ),
              )
            : tail[i - head.length - shown - more],
      ),
    );
  }

  Widget _file((Changed, FileDiff) f, int i, int n) => CardPart(
    first: i == 0,
    last: i == n - 1,
    child: _FileRow(
      f.$1,
      f.$2,
      remarks: this,
      find: find,
      last: i == n - 1,
      open: widget.changes.opened.contains(f.$1.path),
      onOpen: () => widget.changes.toggle(f.$1.path),
      onRead: f.$1.what == 'removed' || widget.onRead == null
          ? null
          : () => widget.onRead!(f.$1.path),
      leading: widget.changes.all?.against != null
          ? null
          : Padding(
              padding: const EdgeInsets.only(left: 6, right: 4),
              child: AxCheck(
                label: 'Commit ${f.$1.path}',
                bare: true,
                value: _can(f.$1) && !_left.contains(f.$1.path),
                onChanged: !_can(f.$1) || _busy
                    ? null
                    : (v) => setState(() => v ? _left.remove(f.$1.path) : _left.add(f.$1.path)),
              ),
            ),
    ),
  );
}

/// A file, and what has changed in it.
class _FileRow extends StatelessWidget {
  const _FileRow(
    this.file,
    this.diff, {
    required this.open,
    required this.onOpen,
    required this.remarks,
    required this.find,
    this.leading,
    this.notes = const [],
    this.tag,
    this.shut = false,
    this.last = false,
    this.onRead,
  });
  final bool last;

  /// The file is read, whole, in the panel.
  final VoidCallback? onRead;

  /// What it is, in a word, where that is more than how it has changed.
  final String? tag;

  /// Nothing can be done with it.
  final bool shut;
  final _Remarks remarks;
  final FindInDiff find;

  final Changed file;
  final FileDiff diff;
  final bool open;
  final VoidCallback onOpen;
  final Widget? leading;

  /// What is to be known of it, and whether somebody should look.
  final List<(String, bool)> notes;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final shape = diffShape(context);
    final lines = diff.lines, add = diff.added, remove = diff.removed, left = diff.left;
    final open = this.open && lines.isNotEmpty;
    final name = oneLine(literal(file.path), 300);
    final row = ChangedRow(
      name,
      added: add,
      removed: remove,
      what: file.what,
      open: open,
      tag: tag ?? (file.what == 'changed' ? null : _upper(file.what)),
      quiet: shut,
      onPressed: lines.isEmpty ? null : onOpen,
    );
    final in_ = leading == null ? 39.0 : 66.0;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            const SizedBox(width: 8),
            ?leading,
            Expanded(child: row),
            if (remarks._added == file.path || remarks._full == file.path)
              Padding(
                padding: const EdgeInsets.only(left: 4),
                child: Semantics(
                  liveRegion: true,
                  child: Text(
                    remarks._full == file.path
                        ? '${Remarks.most} comments wait'
                        : 'In your message',
                    style: t.type.small.ink(c.ink3),
                  ),
                ),
              ),
            if (onRead case final read?)
              AxButton.icon(
                AxIcon.file,
                label: 'Read $name',
                tone: AxTone.quiet,
                size: 28,
                onPressed: read,
              ),
            if (open)
              AxButton.icon(
                AxIcon.comment,
                label: 'Comment on $name',
                tone: AxTone.quiet,
                size: 28,
                onPressed: () => remarks.begin(file.path, file.digest, DiffSide.both, const []),
              ),
            const SizedBox(width: 8),
          ],
        ),
        for (final (note, look) in notes)
          Padding(
            padding: EdgeInsets.fromLTRB(in_, 0, AxSpace.card, 8),
            child: look
                ? Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Padding(
                        padding: const EdgeInsets.only(top: 2),
                        child: AxGlyph(AxIcon.warn, color: c.attention),
                      ),
                      const SizedBox(width: 8),
                      Expanded(child: Text(visible(note), style: t.type.label.ink(c.ink2))),
                    ],
                  )
                : Text(visible(note), style: t.type.label.ink(c.ink3)),
          ),
        if (open)
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 0, 10, 10),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                DiffLines(
                  lines,
                  path: file.path,
                  shape: shape,
                  name: name,
                  lit: find.lit?.$1 == file.path ? find.lit!.$2 : null,
                  litKey: find.place,
                  onRange: (side, l) => remarks.begin(file.path, file.digest, side, l),
                  notes: remarks.notes(file.path, shape.space ? lines : withoutSpace(lines)),
                ),
                if (left > 0)
                  Padding(
                    padding: const EdgeInsets.only(top: 4),
                    child: Text('$left more lines', style: t.type.label.ink(c.ink3)),
                  ),
              ],
            ),
          ),
        if (!last)
          const Padding(
            padding: EdgeInsets.symmetric(horizontal: AxSpace.card),
            child: Hairline(),
          ),
      ],
    );
  }
}

String _upper(String s) => s.isEmpty ? s : s[0].toUpperCase() + s.substring(1);

/// Finding in the changes that are shown, with the key for finding while the panel has the keyboard.
mixin _Finds<W extends StatefulWidget> on State<W> {
  FindInDiff get find;
  bool _within = false;

  Widget finding(Widget list) => Focus(
    focusNode: find.home,
    includeSemantics: false,
    onFocusChange: (v) => setState(() => _within = v),
    child: OnCommand(
      Command.findHere,
      _within ? find.begin : null,
      child: ListenableBuilder(
        listenable: find,
        builder: (context, list) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (find.open) FindInDiffBar(find),
            Expanded(child: list!),
          ],
        ),
        child: list,
      ),
    ),
  );

  Widget get findKey => AxButton.icon(
    AxIcon.search,
    label: 'Find in the changes',
    shortcut: Keymap.of(context).labelOf(Command.findHere),
    tone: AxTone.quiet,
    size: 26,
    onPressed: find.open ? find.close : find.begin,
  );

  @override
  void dispose() {
    find.dispose();
    super.dispose();
  }
}

/// What a person says about lines of a file, where the lines are. It is kept with what is being said
/// to the agent, so that it is there again when the panel has shown something else.
mixin _Remarks<W extends StatefulWidget> on State<W> {
  /// Its person wants to see where one is, and it is about a change: once that is on the screen.
  void _review(ScrollController scroll, int Function(String path) at, void Function(String) open) {
    final r = _remarks.wanted;
    if (r == null || r.reads) return;
    final i = max(0, at(r.path));
    _remarks.wanted = null;
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted) return;
      open(r.path);
      await WidgetsBinding.instance.endOfFrame;
      if (await reach(scroll, i * _rowHeight, () => r.focus.context) != null) {
        r.focus.requestFocus();
      }
    });
  }

  /// Of a file that is not open, at least.
  static const _rowHeight = 30.0;

  String? _added, _full;

  /// Who it is for, and what is being said to them.
  (String, Draft) get told;
  Remarks get _remarks => told.$2.remarks;

  /// [lines]: none, about the whole file.
  void begin(String path, String? digest, DiffSide side, List<DiffLine> lines) {
    final r = _remarks.begin(path, lines, side: side, digest: digest);
    setState(() {
      _added = null;
      _full = r == null ? path : null;
    });
  }

  /// Those about files that show no lines here (any more): over the list, or nobody could read or
  /// change what goes with the next message.
  List<Widget> _strays(Iterable<FileDiff?> files) {
    final here = {
      for (final f in files)
        if (f != null && f.lines.isNotEmpty) f.path,
    };
    final t = Ax.of(context);
    return [
      for (final r in _remarks.all)
        if (!r.reads && !here.contains(r.path))
          Column(
            key: ValueKey((r, 'stray')),
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(AxSpace.card, 6, AxSpace.card, 0),
                child: Text(
                  '${oneLine(literal(r.path), 300)} is not in this list',
                  style: t.type.small.ink(t.colors.ink3),
                ),
              ),
              RemarkEditor(
                r,
                told.$2,
                agent: told.$1,
                onAdded: () => setState(() => _added = r.path),
              ),
            ],
          ),
    ];
  }

  /// What others have found there.
  List<DiffNote> noted(String path, List<DiffLine> shown) => const [];

  /// What stands under the lines of [path], as they are shown.
  List<DiffNote> notes(String path, List<DiffLine> shown) => [
    ...noted(path, shown),
    for (final r in _remarks.all)
      if (r.path == path && !r.reads)
        DiffNote(
          switch (r.among(shown)) {
            // Shown without white space, they are not lines of their own.
            null => [?shown.where((l) => l.number == r.lines.last.number).firstOrNull],
            final here => here,
          },
          side: r.side,
          RemarkEditor(
            r,
            told.$2,
            agent: told.$1,
            key: ValueKey(r),
            onAdded: () => setState(() => _added = path),
          ),
        ),
  ];
}

/// What others found in the work that is shown (decision 0039): over the files, and under the lines
/// it is about.
mixin _Checked<W extends StatefulWidget> on _Remarks<W> {
  Checks? _checks;

  /// Which repository is shown; how one is led to a file, and to an agent.
  String get checkedIn;
  ScrollController get _scroll;
  void openFor(String path);
  double before(String path);
  List<DiffLine> linesOf(String path);
  ValueChanged<String>? get showsAgent;

  void follow(SessionModel session, String? agent) {
    if (identical(_checks?.session, session) && _checks?.agent == agent) return;
    _checks?.dispose();
    _checks = agent == null ? null : Checks(session, agent);
  }

  List<Listenable> get checking => [?_checks, told.$2.decided];

  Future<void> _show(Finding f) async {
    openFor(f.path);
    await WidgetsBinding.instance.endOfFrame;
    if (mounted) await reach(_scroll, before(f.path), () => f.at.currentContext);
  }

  List<Widget> checked() => [
    for (final k in _checks?.of(checkedIn) ?? const <Check>[])
      if (CheckPart.of(k, told.$2))
        CheckPart(
          k,
          told.$2,
          agent: told.$1,
          onAgent: showsAgent == null ? null : () => showsAgent!(k.reviewer.id),
          onShow: (f) => unawaited(_show(f)),
          stands: (f) => f.about!.among(linesOf(f.path)) != null,
          key: ValueKey((k.reviewer.id, 'check')),
        ),
  ];

  @override
  List<DiffNote> noted(String path, List<DiffLine> shown) => [
    for (final k in _checks?.of(checkedIn) ?? const <Check>[])
      for (final f in k.found)
        if (f.path == path && f.about != null && !told.$2.decided.has(k, f))
          // Where its lines are now. If they have changed since, it stands over the files alone.
          if (f.about!.lines.isNotEmpty)
            if (f.about!.among(shown) case final here?)
              DiffNote(here, side: f.about!.side, FoundNote(k, f, told.$2, key: f.at)),
  ];

  @override
  void dispose() {
    _checks?.dispose();
    super.dispose();
  }
}

/// What an agent has changed in its own copy of the folder, and what of it is brought in. Nothing is,
/// unless it is pressed here.
class CopyView extends StatefulWidget {
  const CopyView(
    this.store,
    this.session,
    this.agent, {
    required this.draft,
    super.key,
    this.lead = const [],
    this.tail = const [],
    this.onRead,
    this.onCheck,
    this.onAgent,
  });

  /// Has another look over what it changed; and shows an agent.
  final VoidCallback? onCheck;
  final ValueChanged<String>? onAgent;
  final List<Widget> lead, tail;

  /// A file of the copy is to be read, by its path in it.
  final ValueChanged<String>? onRead;
  final HostStore store;
  final SessionModel session;
  final AgentModel agent;

  /// What is being written to the agent.
  final Draft draft;
  @override
  State<CopyView> createState() => _CopyViewState();
}

class _CopyViewState extends State<CopyView>
    with _Remarks<CopyView>, _Finds<CopyView>, _Checked<CopyView> {
  @override
  late final find = FindInDiff(
    isOpen: (p) => !_shut.contains(p),
    setOpen: (p, {required open}) => setState(() => open ? _shut.remove(p) : _shut.add(p)),
    at: (p) => (_scroll, (_all?.files.indexWhere((f) => f.path == p) ?? 0) * _Remarks._rowHeight),
  );

  Object? _searched;
  void _search(DiffShape shape) {
    final now = (_all, _diffs, shape.space);
    if (now == _searched || _all == null) return;
    _searched = now;
    scheduleMicrotask(() {
      if (!mounted) return;
      find.take(
        [for (final f in now.$1!.files) now.$2[f.path] ?? FileDiff(f.path)],
        whole: now.$1!.whole,
        space: now.$3,
      );
    });
  }

  @override
  (String, Draft) get told => (widget.agent.name, widget.draft);

  CopyChanges? _all;
  Map<String, FileDiff?> _diffs = const {};
  String? _problem, _said;
  bool _busy = false, _again = false, _leaving = false, _wasAtWork = false;
  final _shut = <String>{};
  @override
  final _scroll = ScrollController();

  @override
  String get checkedIn => '';
  @override
  ValueChanged<String>? get showsAgent => widget.onAgent;
  @override
  void openFor(String path) => setState(() => _shut.remove(path));
  @override
  double before(String path) =>
      max(0, _all?.files.indexWhere((f) => f.path == path) ?? 0) * _Remarks._rowHeight;
  @override
  List<DiffLine> linesOf(String path) => _diffs[path]?.lines ?? const [];

  /// What is said stands first.
  void _up() {
    if (_scroll.hasClients) _scroll.jumpTo(0);
  }

  /// What its person has chosen or not, of what they were shown then.
  final _picked = <(String, String?, bool), bool>{};

  bool get _atWork =>
      widget.agent.phase == AgentPhase.running || widget.agent.phase == AgentPhase.asking;

  @override
  void initState() {
    super.initState();
    follow(widget.session, widget.agent.id);
    widget.agent.addListener(_changed);
    _wasAtWork = _atWork;
    unawaited(_look());
  }

  @override
  void didUpdateWidget(CopyView old) {
    super.didUpdateWidget(old);
    follow(widget.session, widget.agent.id);
    if (identical(old.agent, widget.agent)) return;
    // The session was made again under its name: the agent heard from is the new one.
    old.agent.removeListener(_changed);
    widget.agent.addListener(_changed);
    _wasAtWork = _atWork;
    unawaited(_look());
  }

  @override
  void dispose() {
    widget.agent.removeListener(_changed);
    _scroll.dispose();
    super.dispose();
  }

  void _changed() {
    final now = _atWork;
    if (_wasAtWork && !now) unawaited(_look());
    if (_wasAtWork != now) setState(() => _wasAtWork = now);
  }

  Future<void> _look() => _do(() async {});

  /// One thing at a time, and then what there is now.
  Future<void> _do(Future<void> Function() f) async {
    if (_busy) {
      _again = true;
      return;
    }
    setState(() {
      _busy = true;
      _problem = null;
      _leaving = false;
    });
    String? wrong;
    try {
      await f();
    } on Object catch (e) {
      wrong = wordsOf(e);
    }
    // Also after what went wrong: what is shown is what there is.
    try {
      do {
        _again = false;
        final c = await widget.store.copyChanges(widget.session.id, widget.agent.id);
        if (!mounted) return;
        setState(() {
          _all = c;
          _diffs = {
            for (final f in c.files)
              if (f.diff case final d?) f.path: readDiffs(d, most: 600).firstOrNull,
          };
          final now = {for (final f in c.files) (f.path, f.digest, f.run)};
          _picked.removeWhere((k, _) => !now.contains(k));
          final by = {
            for (final f in c.files)
              f.path: (_diffs[f.path]?.lines ?? const <DiffLine>[], f.digest),
          };
          _remarks.settle((path) => by[path]);
        });
      } while (_again);
    } on Object catch (e) {
      wrong ??= wordsOf(e);
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _problem = wrong;
        });
        if (wrong != null) _up();
      }
    }
  }

  /// What somebody should look at first is chosen by hand.
  bool _chosen(CopyFile f) => f.can && (_picked[(f.path, f.digest, f.run)] ?? f.plain);

  static String _files(int n) => n == 1 ? '1 file' : '$n files';

  void _tell(Moved m, String done) {
    if (!mounted) return;
    _picked.clear();
    _up();
    setState(() {
      _said = [
        if (m.done.isNotEmpty) '$done ${_files(m.done.length)}.',
        ..._left(m.left),
      ].join('\n');
    });
  }

  static List<String> _left(List<(String, String)> left) => [
    for (final (path, why) in left.take(5)) '${literal(path)}: $why.',
    if (left.length > 5) 'And ${left.length - 5} more.',
  ];

  Future<void> _bring(List<CopyFile> files) => _do(() async {
    _tell(await widget.store.bringIn(widget.session.id, widget.agent.id, files), 'Applied');
  });

  Future<void> _back(String id) => _do(() async {
    _tell(await widget.store.putBack(widget.session.id, widget.agent.id, id), 'Reverted');
  });

  Future<void> _renew() => _do(() async {
    final (taken, say, left) = await widget.store.renewCopy(widget.session.id, widget.agent.id);
    if (say != null) {
      widget.draft.add(say);
    }
    if (!mounted) return;
    setState(() {
      _said = [
        [
          taken == 0 ? 'Already up to date.' : 'Updated ${_files(taken)} from the folder.',
          if (say != null)
            'Some were changed in both. A message to ${widget.agent.name} about them is written; '
                'it is not sent yet.',
        ].join(' '),
        ..._left(left),
      ].join('\n');
    });
  });

  Future<void> _remove(bool lose) => _do(() async {
    await widget.store.removeCopy(widget.session.id, widget.agent.id, lose: lose);
    if (!mounted) return;
    setState(() => _said = 'The copy was discarded. A new one is made with the next message.');
  });

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, all = _all;
    final files = all?.files ?? const <CopyFile>[];
    final chosen = [
      for (final f in files)
        if (_chosen(f)) f,
    ];
    final made = all?.made ?? false;
    final words = all == null
        ? (_problem ?? 'Loading')
        : !made
        ? '${widget.agent.name} works in a separate copy of the folder. It is made with the first message.'
        : files.isEmpty
        ? (all.ignored + all.odd > 0
              ? 'No differences that can be listed.'
              : 'No differences from the folder.')
        : null;
    final only = <String>[
      if (all != null && !all.whole)
        'more than ${_files(files.length)}'
      else if (files.isNotEmpty)
        _files(files.length),
      if ((all?.ignored ?? 0) > 0) '${all!.ignored} that git ignores',
      if ((all?.odd ?? 0) > 0) '${all!.odd} that cannot be listed',
    ];
    final quiet = _busy || _atWork;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(
          child: ListenableBuilder(
            listenable: Listenable.merge([_remarks, find, ...checking]),
            builder: (context, _) => finding(_list(context, all, files, words, only)),
          ),
        ),
        if (files.isNotEmpty && _atWork)
          Padding(
            padding: const EdgeInsets.fromLTRB(22, 8, 30, 0),
            child: Text(
              '${widget.agent.name} is still working: there may be more changes.',
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: t.type.label.ink(c.ink3),
            ),
          ),
        // What is done with them stands where the reading ends.
        if (made)
          Padding(
            padding: const EdgeInsets.fromLTRB(8, 10, AxSpace.edge, AxSpace.edge),
            child: Wrap(
              spacing: 8,
              runSpacing: 8,
              alignment: WrapAlignment.spaceBetween,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    if (!_leaving)
                      AxButton(
                        label: 'Discard copy…',
                        onPressed: quiet
                            ? null
                            : () {
                                setState(() => _leaving = true);
                                _up();
                              },
                      ),
                    AxButton(
                      label: 'Update from folder',
                      onPressed: quiet ? null : () => unawaited(_renew()),
                    ),
                  ],
                ),
                if (files.isNotEmpty)
                  AxButton(
                    label: chosen.isEmpty ? 'Apply' : 'Apply ${_files(chosen.length)}',
                    tone: AxTone.primary,
                    onPressed: _busy || chosen.isEmpty ? null : () => unawaited(_bring(chosen)),
                  ),
              ],
            ),
          ),
      ],
    );
  }

  /// All of it goes by when there is little room.
  Widget _list(
    BuildContext context,
    CopyChanges? all,
    List<CopyFile> files,
    String? words,
    List<String> only,
  ) {
    final t = Ax.of(context), c = t.colors;
    final quiet = _busy || _atWork;
    _search(diffShape(context));
    if (all != null) {
      _review(_scroll, (path) => files.indexWhere((f) => f.path == path), (path) {
        if (_shut.contains(path)) setState(() => _shut.remove(path));
      });
    }
    final head = <Widget>[
      ...widget.lead,
      ...checked(),
      PanelHeading(
        files.isEmpty
            ? '${widget.agent.name}\'s copy'
            : '${_files(files.length)} in ${widget.agent.name}\'s copy',
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (widget.onCheck case final f? when files.isNotEmpty)
              AxButton(label: 'Have it checked', tone: AxTone.quiet, size: 26, onPressed: f),
            if (files.isNotEmpty) ...[
              findKey,
              DiffMenu(
                onClose: files.every((f) => _shut.contains(f.path))
                    ? null
                    : () => setState(() => _shut.addAll(files.map((f) => f.path))),
              ),
            ],
            AxButton.icon(
              AxIcon.refresh,
              label: 'Refresh',
              tone: AxTone.quiet,
              size: 26,
              onPressed: _busy ? null : () => unawaited(_look()),
            ),
          ],
        ),
        acts: true,
      ),
      if (_leaving)
        Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.card, 0, AxSpace.card, 10),
          child: Wrap(
            spacing: 8,
            runSpacing: 6,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Row(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  if (only.isNotEmpty) ...[
                    Padding(
                      padding: const EdgeInsets.only(top: 3),
                      child: AxGlyph(AxIcon.warn, color: c.attention),
                    ),
                    const SizedBox(width: 6),
                  ],
                  Flexible(
                    child: Text(
                      [
                        only.isEmpty
                            ? 'The folder already has all of its changes.'
                            : 'These are only in the copy and would be lost: ${only.join(', ')}.',
                        if (all?.back != null) 'The last apply could no longer be undone.',
                      ].join(' '),
                      style: t.type.ui.ink(only.isEmpty ? c.ink2 : c.ink1),
                    ),
                  ),
                ],
              ),
              AxButton(
                label: 'Keep',
                autofocus: true,
                onPressed: () => setState(() => _leaving = false),
              ),
              AxButton(
                label: 'Discard copy',
                onPressed: quiet ? null : () => unawaited(_remove(only.isNotEmpty)),
              ),
            ],
          ),
        ),
      if (_problem case final p? when all != null)
        Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.card, 0, AxSpace.card, 8),
          child: Text(visible(p), style: t.type.ui.ink(c.faultText)),
        ),
      if (_said != null || all?.back != null)
        Semantics(
          liveRegion: true,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(AxSpace.card, 0, AxSpace.card, 10),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: Padding(
                    padding: const EdgeInsets.only(top: 4),
                    child: Text(visible(_said ?? ''), style: t.type.ui.ink(c.ink2)),
                  ),
                ),
                if (all?.back case (final id, final n))
                  AxButton(
                    label: 'Undo apply (${_files(n)})',
                    onPressed: _busy ? null : () => unawaited(_back(id)),
                  ),
              ],
            ),
          ),
        ),
      if (words != null)
        Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.card, 2, AxSpace.card, 12),
          child: Text(
            visible(words),
            style: t.type.ui.ink(_problem != null && all == null ? c.faultText : c.ink3),
          ),
        ),
      if (all != null) ..._strays(files.map((f) => _diffs[f.path])),
    ];
    final tail = <Widget>[
      if (words == null && !all!.whole)
        Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.card, 10, AxSpace.card, 0),
          child: Text('There is more than can be shown here.', style: t.type.label.ink(c.ink3)),
        ),
      if (all != null && all.ignored + all.odd > 0)
        Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.card, 10, AxSpace.card, 8),
          child: Text(
            [
              if (all.ignored > 0)
                'Not listed: ${all.ignored} that git ignores and only the copy has.',
              if (all.odd > 0) '${all.odd} could not be copied or listed.',
            ].join(' '),
            style: t.type.small.ink(c.ink3),
          ),
        ),
      const SizedBox(height: 16),
      ...widget.tail,
    ];
    final n = words == null ? files.length : 0;
    return ListView.builder(
      controller: _scroll,
      padding: const EdgeInsets.fromLTRB(8, 0, AxSpace.edge, 4),
      itemCount: head.length + n + tail.length,
      itemBuilder: (context, i) => i < head.length
          ? head[i]
          : i < head.length + n
          ? CardPart(
              first: i == head.length,
              last: i == head.length + n - 1,
              child: _file(files[i - head.length], last: i == head.length + n - 1),
            )
          : tail[i - head.length - n],
    );
  }

  Widget _file(CopyFile f, {required bool last}) {
    final name = oneLine(literal(f.path), 300);
    return _FileRow(
      f,
      _diffs[f.path] ?? FileDiff(f.path),
      remarks: this,
      find: find,
      last: last,
      open: !_shut.contains(f.path),
      onOpen: () => setState(() {
        _shut.contains(f.path) ? _shut.remove(f.path) : _shut.add(f.path);
      }),
      onRead: f.digest == null || widget.onRead == null ? null : () => widget.onRead!(f.path),
      leading: Padding(
        padding: const EdgeInsets.only(left: 6, right: 4),
        child: AxCheck(
          label: 'Apply $name',
          bare: true,
          value: _chosen(f),
          onChanged: !f.can || _busy
              ? null
              : (v) => setState(() => _picked[(f.path, f.digest, f.run)] = v),
        ),
      ),
      shut: !f.can,
      tag: f.never != null
          ? 'Blocked'
          : f.clash
          ? 'Conflict'
          : null,
      notes: [
        if (f.never case final why?) ('Never applied: $why.', false),
        if (f.clash && f.never == null)
          ('Also changed in your folder. Update from folder first.', true),
        if (f.unsettled && f.can)
          (
            'You both changed it, and ${widget.agent.name} has not seen yours. What applying it '
                'would undo is shown here.',
            true,
          ),
        if (f.diff == null && f.can) ('No preview: too large, or not text.', true),
        if (f.runs && f.can) ('Runs when someone builds, tests or installs.', true),
        if (f.others.isNotEmpty)
          ('Also changed by ${f.others.map((o) => oneLine(o, 40)).join(', ')}.', true),
      ],
    );
  }
}

/// How changes are shown, as their person chose.
DiffShape diffShape(BuildContext context) {
  final p = PrefsScope.of(context);
  return DiffShape(side: p.diffSide, space: p.diffSpace, wrap: p.diffWrap);
}

enum _Shape { side, space, wrap, close }

/// How changes are looked at: two sides, white space, long lines; and every file closed.
class DiffMenu extends StatelessWidget {
  const DiffMenu({super.key, this.onClose});

  /// Closes every file that is open; null if none is.
  final VoidCallback? onClose;

  @override
  Widget build(BuildContext context) {
    final prefs = PrefsScope.maybeOf(context);
    final p = PrefsScope.of(context);
    AxIcon? on(bool b) => b ? AxIcon.check : null;
    return AxPopover(
      width: 260,
      alignEnd: true,
      anchor: (context, open, toggle) => AxButton.icon(
        AxIcon.more,
        label: 'How changes are shown',
        tone: AxTone.quiet,
        size: 26,
        onPressed: toggle,
      ),
      panel: (context, close) => AxMenu<_Shape>(
        label: 'How changes are shown',
        items: [
          AxMenuItem(
            _Shape.side,
            'Side by side',
            icon: on(p.diffSide),
            detail: 'Where the panel is wide enough',
          ),
          AxMenuItem(_Shape.space, 'Ignore white space', icon: on(!p.diffSpace)),
          AxMenuItem(_Shape.wrap, 'Wrap long lines', icon: on(p.diffWrap)),
          AxMenuItem(_Shape.close, 'Close all files', enabled: onClose != null),
        ],
        onChosen: (v) {
          close();
          if (prefs == null) return;
          final now = prefs.value;
          switch (v) {
            case _Shape.side:
              prefs.value = now.copyWith(diffSide: !now.diffSide);
            case _Shape.space:
              prefs.value = now.copyWith(diffSpace: !now.diffSpace);
            case _Shape.wrap:
              prefs.value = now.copyWith(diffWrap: !now.diffWrap);
            case _Shape.close:
              onClose?.call();
          }
        },
      ),
    );
  }
}

/// The last commits of a repository, folded until asked for; one pressed shows its message and
/// what it changed.
class GitHistory extends StatefulWidget {
  const GitHistory(this.changes, {super.key});
  final FolderChanges changes;
  @override
  State<GitHistory> createState() => _GitHistoryState();
}

class _GitHistoryState extends State<GitHistory> {
  bool _folded = true;
  List<CommitInfo>? _log;
  String? _problem, _open;
  CommitShown? _shown;

  Future<void> _load() async {
    final c = widget.changes;
    try {
      final log = await c.store.gitLog(c.session.id, repository: c.shown);
      if (mounted) setState(() => _log = log);
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    }
  }

  Future<void> _show(CommitInfo x) async {
    if (_open == x.id) {
      setState(() {
        _open = null;
        _shown = null;
      });
      return;
    }
    setState(() {
      _open = x.id;
      _shown = null;
    });
    final c = widget.changes;
    try {
      final s = await c.store.gitShow(c.session.id, x.id, repository: c.shown);
      if (mounted && _open == x.id) setState(() => _shown = s);
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Padding(
      padding: const EdgeInsets.only(top: 10),
      child: PanelGroup(
        'History',
        null,
        folded: _folded,
        onFold: () {
          setState(() => _folded = !_folded);
          if (!_folded && _log == null) unawaited(_load());
        },
        [
          if (_problem case final p?)
            Padding(
              padding: const EdgeInsets.fromLTRB(AxSpace.card, 4, AxSpace.card, 4),
              child: Text(visible(p), style: t.type.small.ink(c.faultText)),
            ),
          for (final x in _log ?? const <CommitInfo>[]) ...[
            ChangedRow(
              oneLine(literal(x.subject), 120),
              added: 0,
              removed: 0,
              what:
                  '${x.id.substring(0, x.id.length.clamp(0, 7))} · ${oneLine(literal(x.author), 40)}',
              open: _open == x.id,
              onPressed: () => unawaited(_show(x)),
            ),
            if (_shown case final s? when _open == x.id)
              Padding(
                padding: const EdgeInsets.fromLTRB(10, 0, 10, 10),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Padding(
                      padding: const EdgeInsets.fromLTRB(4, 2, 4, 8),
                      child: Text(visible(s.message), style: t.type.ui.ink(c.ink2)),
                    ),
                    for (final f in readDiffs(s.diff, most: 300)) ...[
                      Padding(
                        padding: const EdgeInsets.fromLTRB(4, 6, 4, 4),
                        child: Text(
                          oneLine(literal(f.path), 200),
                          style: t.type.smallStrong.ink(c.ink2),
                        ),
                      ),
                      DiffLines(f.lines, path: f.path, shape: diffShape(context)),
                    ],
                  ],
                ),
              ),
          ],
        ],
      ),
    );
  }
}
