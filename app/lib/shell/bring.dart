import 'dart:async';

import 'package:flutter/widgets.dart';

import '../host/earlier.dart';
import '../host/host_store.dart';
import '../host/proto.dart';
import '../host/session_model.dart';
import '../transcript/safe_text.dart';
import '../transcript/transcript_view.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/overlay.dart';
import '../ui/tokens.dart';
import 'outside.dart';
import 'start.dart';

/// Earlier conversations of Claude Code and Codex in one folder, to be brought in (decision 0026).
/// Nothing of theirs is read before its person presses Look, and then only of what is named here.
class BringPage extends StatefulWidget {
  const BringPage(this.store, {required this.onOpen, required this.onDone, this.folder, super.key});
  final HostStore store;
  final String? folder;

  /// Shows a session.
  final ValueChanged<String> onOpen;
  final VoidCallback onDone;
  @override
  State<BringPage> createState() => _BringPageState();
}

/// A program and, beside its first, an account of it.
typedef _Source = (String program, String? account);

class _BringPageState extends State<BringPage> {
  late final _folder = TextEditingController(text: widget.folder ?? '')..addListener(_named);
  _Source _of = ('claude', null);

  /// What was found, and of what: another folder or program is another list.
  Looked? _found;
  final _chosen = <String>{};

  /// What came of bringing one in, by its id.
  final _came = <String, Brought>{};
  Access? _wants;
  bool _trust = false, _busy = false;
  int _shown = _page, _asked = 0;
  String? _problem;
  static const _page = 50;

  @override
  void initState() {
    super.initState();
    if (_harness('claude')?.program == null && _harness('codex')?.program != null) {
      _of = ('codex', null);
    }
  }

  @override
  void dispose() {
    _folder.dispose();
    super.dispose();
  }

  HarnessInfo? _harness(String id) => widget.store.harnesses.where((h) => h.id == id).firstOrNull;
  HarnessInfo? get _program => _harness(_of.$1);
  String get _name => _program?.name ?? (_of.$1 == 'codex' ? 'Codex' : 'Claude Code');
  String get _at => wholePath(_folder.text.trim());

  /// What its person chose, if this program has a mode for it; otherwise as a new session has it:
  /// asking first if it can, working if not. One program's is not taken over to another.
  Access get _access {
    final can = _program?.access ?? Access.values;
    if (_wants case final a? when can.contains(a)) return a;
    return [Access.ask, Access.work, Access.read].where(can.contains).firstOrNull ?? Access.ask;
  }

  /// What is shown is of what was named when it was looked for.
  void _forget() {
    _asked++;
    _found = null;
    _problem = null;
    _trust = false;
    _busy = false;
    _shown = _page;
    _chosen.clear();
    _came.clear();
  }

  String _was = '';
  void _named() {
    // The place of the cursor is not another folder.
    if (_folder.text == _was) return;
    _was = _folder.text;
    setState(_forget);
  }

  Future<void> _look() async {
    setState(() {
      _forget();
      _busy = true;
    });
    final n = _asked;
    try {
      final f = await widget.store.earlier(_at, _of.$1, account: _of.$2);
      if (mounted && n == _asked) setState(() => _found = f);
    } on Object catch (e) {
      if (mounted && n == _asked) setState(() => _problem = wordsOf(e));
    } finally {
      if (mounted && n == _asked) setState(() => _busy = false);
    }
  }

  Future<void> _bring() async {
    // In the order they stand in.
    final ids = [
      for (final c in _found!.conversations)
        if (_chosen.contains(c.id)) c.id,
    ];
    setState(() {
      _busy = true;
      _problem = null;
    });
    final n = _asked;
    try {
      final got = await widget.store.bring(
        _at,
        _of.$1,
        ids,
        account: _of.$2,
        access: _access,
        trust: _trust,
      );
      if (!mounted || n != _asked) return;
      // One that was asked for by itself is what its person wants to see.
      if (got.length == 1 && got.single.session != null) return widget.onOpen(got.single.session!);
      setState(() {
        for (final b in got) {
          _came[b.id] = b;
          if (b.session != null) _chosen.remove(b.id);
        }
      });
    } on Object catch (e) {
      if (mounted && n == _asked) setState(() => _problem = wordsOf(e));
    } finally {
      if (mounted && n == _asked) setState(() => _busy = false);
    }
  }

  String? _here(Conversation c) => _came[c.id]?.session ?? c.session;

  static String _when(int at) {
    final d = DateTime.fromMillisecondsSinceEpoch(at);
    String two(int n) => '$n'.padLeft(2, '0');
    return '${d.year}-${two(d.month)}-${two(d.day)} ${two(d.hour)}:${two(d.minute)}';
  }

  Widget _row(AxTheme t, Conversation x) {
    final c = t.colors, here = _here(x);
    final title = x.title.isEmpty ? 'Without a title' : oneLine(literal(x.title), 120);
    final words = [
      if (x.at > 0) _when(x.at),
      bytesOf(x.bytes),
      if (here != null) 'here already',
    ].join(' · ');
    final why = switch (_came[x.id]?.why) {
      final w? => 'Not brought in: ${visible(w)}',
      null => null,
    };
    final body = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          title,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: t.type.uiMedium.ink(here == null ? c.ink1 : c.ink2),
        ),
        Text(words, style: t.type.small.ink(c.ink3)),
        if (why != null) Text(why, style: t.type.small.ink(c.faultText)),
      ],
    );
    final act = _busy
        ? null
        : () => setState(() => _chosen.contains(x.id) ? _chosen.remove(x.id) : _chosen.add(x.id));
    return Row(
      children: [
        if (here == null) ...[
          AxCheck(
            label: [title, words, ?why].join(', '),
            bare: true,
            value: _chosen.contains(x.id),
            onChanged: act == null ? null : (_) => act(),
          ),
          const SizedBox(width: 12),
          Expanded(
            // The whole row is the check's; it has its name from there.
            child: ExcludeSemantics(
              child: GestureDetector(behavior: HitTestBehavior.opaque, onTap: act, child: body),
            ),
          ),
        ] else ...[
          SizedBox(
            // As wide as the check of the others.
            width: 17,
            child: FittedBox(child: AxGlyph(AxIcon.check, color: c.ink3)),
          ),
          const SizedBox(width: 12),
          Expanded(child: body),
          const SizedBox(width: 10),
          AxButton(label: 'Open', onPressed: () => widget.onOpen(here)),
        ],
      ],
    );
  }

  List<Widget> _list(AxTheme t, Looked found) {
    final c = t.colors, all = found.conversations;
    final open = [
      for (final x in all)
        if (_here(x) == null) x.id,
    ];
    final every = open.isNotEmpty && open.every(_chosen.contains);
    final missing = [
      if (!found.whole)
        'Not all of $_name\'s files were looked at: there are too many, or some are too long.',
      if (found.packed > 0)
        found.packed == 1
            ? '1 older conversation, of whatever folder, is compressed and not read.'
            : '${found.packed} older conversations, of whatever folder, are compressed and not read.',
    ].join(' ');
    final h = _program;
    final must = (h?.needsTrust ?? false) && !_trust;
    final note = h?.program == null
        ? '$_name is not on this computer: it could not go on with them.'
        : _busy
        ? 'Bringing in'
        : must && _chosen.isNotEmpty
        ? 'Allow the folder\'s settings first.'
        : null;
    return [
      const SizedBox(height: 24),
      if (all.isEmpty)
        Semantics(
          liveRegion: true,
          child: Text('$_name has no conversations of this folder.', style: t.type.ui.ink(c.ink2)),
        )
      else ...[
        Semantics(
          liveRegion: true,
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Padding(
                padding: const EdgeInsets.only(top: 2),
                child: AxGlyph(AxIcon.warn, color: c.attentionText),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Text.rich(
                  TextSpan(
                    text: 'These can hold secrets you pasted. ',
                    style: t.type.uiMedium,
                    children: [
                      TextSpan(
                        text:
                            'What looks like a key is taken out, which finds the usual ones and '
                            'not all.',
                        style: t.type.ui.ink(c.ink2),
                      ),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
        const SizedBox(height: 12),
        Card([
          if (open.length > 1)
            AxCheck(
              label: 'All ${open.length}',
              value: every,
              onChanged: _busy
                  ? null
                  : (v) => setState(() => v ? _chosen.addAll(open) : _chosen.clear()),
            ),
          for (final x in all.take(_shown)) _row(t, x),
        ]),
        if (all.length > _shown)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Align(
              alignment: Alignment.centerLeft,
              child: AxButton(
                label: 'Show ${(all.length - _shown).clamp(1, _page)} more',
                onPressed: () => setState(() => _shown += _page),
              ),
            ),
          ),
      ],
      if (missing.isNotEmpty) ...[
        const SizedBox(height: 10),
        Text(missing, style: t.type.label.ink(c.ink3)),
      ],
      if (open.isNotEmpty) ...[
        const SizedBox(height: 16),
        if (h?.needsTrust ?? false) ...[
          OptionLine(
            label: 'Use this folder\'s agent settings',
            note: '$_name cannot be told to ignore them. They can name programs that it starts.',
            value: _trust,
            onChanged: (v) => setState(() => _trust = v),
          ),
          const SizedBox(height: 12),
        ],
        if (note != null) ...[
          Semantics(liveRegion: true, child: Text(note, style: t.type.label.ink(c.ink3))),
          const SizedBox(height: 8),
        ],
        _Ends(
          AccessKey(
            _access,
            can: h?.access ?? Access.values,
            of: _name,
            onChanged: (v) => setState(() => _wants = v),
          ),
          AxButton(
            label: _chosen.isEmpty ? 'Bring in' : 'Bring in ${_chosen.length}',
            tone: AxTone.primary,
            onPressed: _chosen.isEmpty || _busy || must || h?.program == null
                ? null
                : () => unawaited(_bring()),
          ),
        ),
      ],
    ];
  }

  Future<void> _choose() async {
    final f = await chooseFolder(_at);
    if (f != null && mounted) _folder.text = f;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.store,
    builder: (context, _) {
      final t = Ax.of(context), c = t.colors, s = widget.store;
      final ready = !_busy && _at.isNotEmpty && s.phase == HostPhase.connected;
      final sources = <AxMenuItem<_Source>>[
        AxMenuItem(const ('claude', null), 'Claude Code', mark: markOf(null, null, 'claude')),
        for (final a in s.accountsOf('claude'))
          AxMenuItem(
            ('claude', a.id),
            'Claude Code, ${oneLine(literal(a.name), 40)}',
            mark: markOf(null, null, 'claude'),
          ),
        AxMenuItem(const ('codex', null), 'Codex', mark: markOf(null, null, 'codex')),
      ];
      return PageFrame(problem: _problem, [
        Text(
          'What you and Claude Code or Codex said in a folder before becomes sessions here, and the '
          'same program goes on with them. Nothing is read before you press Look.',
          style: t.type.ui.ink(c.ink2),
        ),
        const SizedBox(height: 20),
        FormPart(
          'Folder',
          child: Row(
            children: [
              Expanded(
                child: AxField(
                  label: 'Folder',
                  controller: _folder,
                  mono: true,
                  placeholder: '~/project',
                  onSubmitted: (_) => ready ? unawaited(_look()) : null,
                ),
              ),
              const SizedBox(width: 8),
              AxButton(label: 'Choose…', onPressed: () => unawaited(_choose())),
            ],
          ),
        ),
        _Ends(
          AxSelect<_Source>(
            label: 'From',
            items: sources,
            value: _of,
            onChanged: (v) => setState(() {
              _forget();
              _of = v;
            }),
          ),
          Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              AxButton(label: 'Done', onPressed: widget.onDone),
              const SizedBox(width: 8),
              AxButton(
                label: _busy && _found == null
                    ? 'Looking'
                    : _found == null
                    ? 'Look'
                    : 'Look again',
                // Once there is a list, that is what is acted on.
                tone: _found == null ? AxTone.primary : AxTone.key,
                onPressed: ready ? () => unawaited(_look()) : null,
              ),
            ],
          ),
        ),
        if (_found case final f?) ..._list(t, f),
      ]);
    },
  );
}

/// Something at the left and keys at the right; under each other where there is no room.
class _Ends extends StatelessWidget {
  const _Ends(this.left, this.right);
  final Widget left, right;
  @override
  Widget build(BuildContext context) => Wrap(
    alignment: WrapAlignment.spaceBetween,
    crossAxisAlignment: WrapCrossAlignment.center,
    spacing: 12,
    runSpacing: 8,
    children: [left, right],
  );
}

/// Before the first message to one that was brought in: that its program went on with it meanwhile,
/// or does not have it any more. Two that write one conversation lose what was said.
class OriginalNote extends StatefulWidget {
  const OriginalNote(this.store, this.session, {super.key});
  final HostStore store;
  final SessionModel session;
  @override
  State<OriginalNote> createState() => _OriginalNoteState();
}

class _OriginalNoteState extends State<OriginalNote> with WidgetsBindingObserver {
  Original? _now;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    unawaited(_ask());
  }

  /// Its person comes back from elsewhere, where they may have gone on with it.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) unawaited(_ask());
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  Future<void> _ask() async {
    if (widget.session.goesOn) return;
    try {
      final o = await widget.store.original(widget.session.id);
      if (mounted) setState(() => _now = o);
    } on Object {
      // The run says it too.
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, now = _now;
    if (now == null || widget.session.goesOn) return const SizedBox.shrink();
    final name = widget.store.harnessName(now.program);
    final words = switch (now.state) {
      OriginalState.changed =>
        'This conversation went on in $name after it was brought in. $name goes on with all of it; '
            'what was said there since is not shown here. Do not go on with it in both places.',
      OriginalState.gone =>
        '$name\'s file of this conversation is not where it was. If $name does not have it any '
            'more, it begins anew.',
      _ => null,
    };
    if (words == null) return const SizedBox.shrink();
    return Semantics(
      liveRegion: true,
      child: Padding(
        padding: const EdgeInsets.only(bottom: 10),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.only(top: 2),
              child: AxGlyph(AxIcon.warn, color: c.attentionText),
            ),
            const SizedBox(width: 8),
            Expanded(child: Text(words, style: t.type.ui.ink(c.ink2))),
          ],
        ),
      ),
    );
  }
}
