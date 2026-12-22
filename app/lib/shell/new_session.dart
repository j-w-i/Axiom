import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../patterns/composer.dart';
import '../patterns/execution.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/editable.dart';
import '../ui/icons.dart';
import '../ui/overlay.dart';
import '../ui/prefs.dart';
import '../ui/press.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'attach.dart';
import 'handed.dart';
import 'model_picker.dart';
import 'offers.dart';
import 'outside.dart';
import 'plans.dart';
import 'start.dart';

/// A conversation that has not begun: where it is written, what it runs on and where it works. What
/// is sent begins it. The same for another agent of a session.
class StartPage extends StatefulWidget {
  const StartPage(
    this.draft, {
    required this.onStarted,
    required this.onAccounts,
    this.onBring,
    this.onCancel,
    super.key,
  });

  /// Leaves it as it is; null where there is nothing to go back to.
  final VoidCallback? onCancel;
  final StartDraft draft;
  final ValueChanged<String> onStarted;
  final VoidCallback onAccounts;

  /// Shows where earlier conversations are brought in, of the folder that is chosen.
  final VoidCallback? onBring;
  @override
  State<StartPage> createState() => _StartPageState();
}

class _StartPageState extends State<StartPage> {
  StartDraft get d => widget.draft;

  @override
  void initState() {
    super.initState();
    d.recall();
    if (d.names != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => mounted ? _name.requestFocus() : null);
    }
  }

  final _name = FocusNode(debugLabel: 'name');
  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _attach() async {
    final paths = await chooseFiles();
    if (mounted) d.enclosed.files(d.store, paths);
  }

  Future<bool> _start(Connection? c) async {
    final key = offerKey(d.ofAccounts ? listedAs : d.harness, d.on, d.model.text.trim());
    final id = await d.start(c, () => mounted);
    if (id != null && mounted) {
      final all = PrefsScope.maybeOf(context);
      all?.value = all.value.using(key);
      widget.onStarted(id);
    }
    return id != null;
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {const SingleActivator(LogicalKeyboardKey.escape): ?widget.onCancel},
    child: ListenableBuilder(
      listenable: Listenable.merge([d.store, d]),
      builder: (context, _) => _page(context),
    ),
  );

  Widget _page(BuildContext context) {
    final s = d.store;
    final t = Ax.of(context), c = t.colors;
    final own = d.ofAccounts, adds = d.into != null, to = d.to;
    final all = s.own;
    final chosen = all.where((x) => x.id == d.connection).firstOrNull ?? all.firstOrNull;
    if (chosen != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => d.ask(chosen.id));
    }
    final other = d.delegated;
    bool filled(TextEditingController x) => x.text.trim().isNotEmpty;
    // What has to be set before it can begin, in the order it is looked for.
    final missing = s.phase != HostPhase.connected
        ? 'Waiting for the host.'
        : own && chosen == null
        ? 'Add an account $to.'
        : own && !filled(d.model)
        ? 'Choose a model $to.'
        : !own && other == null
        ? 'That harness is not on this computer any more.'
        : own && other != null && other.program == null
        ? '${other.name} is not on this computer: Settings says how to install it.'
        : !adds && !filled(d.folder)
        ? 'Choose a folder $to.'
        : d.needsTrust && !d.trust
        ? '${other?.name ?? 'It'} cannot ignore the folder\'s own settings: allow them $to.'
        : d.names != null && !filled(d.name)
        ? 'Name it $to.'
        : d.wants == null
        ? null
        : '${d.wants} $to.';
    final said = d.busy
        ? d.doing
        : missing ??
              (!own
                  ? 'Runs outside Axiom\'s sandbox. You approve each start.'
                  : other != null
                  ? 'Runs in ${other.name}. You approve each start.'
                  : 'Runs in the harness chosen in Settings. You approve each start.');
    final ready =
        missing == null &&
        !d.busy &&
        !d.handed.held &&
        (adds || filled(d.say) || !d.enclosed.isEmpty);
    final files = EnclosedRow(
      d.enclosed,
      s,
      onInline: (text) {
        final was = d.say.text.trimRight();
        d.say.text = was.isEmpty ? text : '$was\n\n$text';
      },
    );
    final page = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Semantics(
          header: true,
          child: Text(d.heading, textAlign: TextAlign.center, style: t.type.heading),
        ),
        const SizedBox(height: 22),
        Composer(
          key: ObjectKey(d),
          label: 'Task',
          placeholder: d.asks,
          action: d.act,
          sign: d.sign,
          controller: d.say,
          ready: ready,
          autofocus: d.names == null,
          high: 64,
          header: d.names == null
              ? Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (HandedNote.of(d.handed)) HandedNote(d.handed, busy: d.busy),
                    files,
                  ],
                )
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Padding(
                      padding: const EdgeInsets.fromLTRB(AxSpace.edge, 13, AxSpace.edge, 10),
                      child: AxEditable(
                        label: 'Name',
                        placeholder: d.names!,
                        controller: d.name,
                        focusNode: _name,
                        style: t.type.uiStrong.copyWith(fontSize: 15),
                        maxLines: 1,
                        onSubmitted: (_) => FocusScope.of(context).nextFocus(),
                      ),
                    ),
                    const Padding(
                      padding: EdgeInsets.symmetric(horizontal: AxSpace.edge),
                      child: Hairline(),
                    ),
                    ?d.over(context),
                    files,
                  ],
                ),
          onSubmit: (_) => _start(chosen),
          onAttach: d.attaches && !d.busy ? () => unawaited(_attach()) : null,
          onLong: d.attaches && !d.busy ? (text) => d.enclosed.pasted(s, text) : null,
          leading: [
            if (own && all.isEmpty)
              AxButton(
                label: 'Add an account or server',
                icon: AxIcon.plus,
                tone: AxTone.quiet,
                onPressed: widget.onAccounts,
              ),
            if (sourcesOf(s).isNotEmpty)
              ModelKey(
                s,
                Running(
                  harness: d.harness,
                  connection: d.on,
                  account: own,
                  model: d.model.text.trim(),
                  effort: d.effort,
                  speed: d.speed,
                ),
                of: d,
                onModel: d.choose,
                onEffort: (v) => d.change(() => d.effort = v),
                onSpeed: (v) => d.change(() => d.speed = v),
                advanced: [if (PrefsScope.of(context).harnesses) _harness()],
                onModels: widget.onAccounts,
              ),
            if (!d.onlyReads && (!own || all.isNotEmpty))
              AccessKey(
                d.access,
                can: d.can,
                of: other?.name ?? 'Axiom',
                onChanged: (v) => d.change(() => d.access = v),
              ),
          ],
        ),
        const SizedBox(height: 6),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: AxSpace.chip),
          child: Wrap(
            spacing: 2,
            runSpacing: 2,
            children: [
              if (!adds) _FolderKey(d),
              if (d.access != Access.read)
                AxSelect<bool>(
                  label: 'Works in',
                  quiet: true,
                  icon: AxIcon.branch,
                  items: [
                    const AxMenuItem(false, 'In the folder', detail: 'changes it as it goes'),
                    AxMenuItem(
                      true,
                      'In a separate copy',
                      detail: 'it starts there, but is not held to it',
                    ),
                  ],
                  value: d.apart,
                  onChanged: (v) => d.change(() => d.apart = v),
                ),
              if (!own || d.needsTrust) _SettingsKey(d),
              if (widget.onBring case final f? when !adds)
                AxButton(
                  label: 'Bring in earlier conversations',
                  icon: AxIcon.chat,
                  tone: AxTone.quiet,
                  onPressed: f,
                ),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.edge, 8, AxSpace.edge, 0),
          child: Semantics(
            liveRegion: missing != null,
            child: Text(said, style: t.type.label.ink(c.ink3)),
          ),
        ),
        // Said, and nothing more: it may be begun all the same, and no other account is chosen.
        if (!own)
          Padding(
            padding: const EdgeInsets.fromLTRB(AxSpace.edge, 8, AxSpace.edge, 0),
            child: PlanWarning(s, d.harness, d.on),
          ),
        if (d.problem case final p?)
          Semantics(
            liveRegion: true,
            child: Padding(
              padding: const EdgeInsets.fromLTRB(AxSpace.edge, 10, AxSpace.edge, 0),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(top: 2),
                    child: AxGlyph(AxIcon.warn, color: c.faultText),
                  ),
                  const SizedBox(width: 8),
                  Expanded(child: Text(visible(p), style: t.type.ui.ink(c.faultText))),
                ],
              ),
            ),
          ),
      ],
    );
    return LayoutBuilder(
      builder: (context, box) => SingleChildScrollView(
        child: ConstrainedBox(
          constraints: BoxConstraints(minHeight: box.maxHeight),
          child: Align(
            alignment: const Alignment(0, -.2),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 700 + 2 * AxSpace.gutter),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(AxSpace.gutter, 16, AxSpace.gutter, 24),
                child: page,
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// Which program it is, for those who choose that themselves.
  ExecutionChoice _harness() {
    final s = d.store;
    final here = [
      for (final h in s.harnesses)
        if (h.program != null && !h.runsAccounts) h,
    ];
    // Those that most people would look for: that they are not there is said.
    final missing = [
      for (final h in s.harnesses)
        if (h.program == null && !h.runsAccounts && const {'claude', 'codex'}.contains(h.id)) h,
    ];
    final chosen = runnerOf(s, chosenRunner);
    return ExecutionChoice(
      'Harness',
      [
        // Those that run the models of accounts, the one chosen in Settings first.
        if (chosen == null)
          const AxMenuItem(chosenRunner, 'As in Settings', detail: 'your accounts'),
        for (final h in [?chosen, ...s.harnesses.where((h) => h.runsAccounts && !h.chosen)])
          AxMenuItem(
            h.id,
            oneLine(h.name, 40),
            detail: h.chosen ? 'your accounts, as in Settings' : 'your accounts',
            mark: markOf(null, null, h.id),
            enabled: h.program != null || h.chosen,
            why: h.program == null && !h.chosen ? 'not on this computer' : null,
          ),
        for (final h in here)
          AxMenuItem(
            h.id,
            oneLine(h.name, 40),
            detail: h.own ? 'your own' : 'its own sign-in',
            mark: markOf(null, null, h.id),
          ),
        for (final h in missing)
          AxMenuItem(
            h.id,
            oneLine(h.name, 40),
            mark: markOf(null, null, h.id),
            enabled: false,
            why: h.problem != null && !h.problem!.contains('is not in any of')
                ? oneLine(h.problem!, 80)
                : 'not on this computer',
          ),
      ],
      d.harness == chosenRunner ? chosen?.id ?? chosenRunner : d.harness,
      d.runWith,
    );
  }
}

/// Where it works: one that was worked in before, one that is written, or one that is looked for in
/// the system's own window.
class _FolderKey extends StatelessWidget {
  const _FolderKey(this.d);
  final StartDraft d;

  Future<void> _look(BuildContext context) async {
    final f = await chooseFolder(wholePath(d.folder.text.trim()));
    if (f != null && context.mounted) d.change(() => d.folder.text = f);
  }

  @override
  Widget build(BuildContext context) {
    final at = d.folder.text.trim();
    final name = oneLine(literal(_tail(at)), 60);
    return AxPopover(
      width: 360,
      anchor: (context, open, toggle) => AxChip(
        label: at.isEmpty ? 'Folder: none' : 'Folder: ${oneLine(literal(at), 200)}',
        words: at.isEmpty ? 'Choose a folder' : name,
        icon: AxIcon.folder,
        calls: at.isEmpty,
        open: open,
        onPressed: toggle,
      ),
      panel: (_, close) => _Folders(
        at: at,
        recent: recentFolders(d.store.sessions),
        onChosen: (f) {
          close();
          d.change(() => d.folder.text = f);
        },
        onLook: () {
          close();
          unawaited(_look(context));
        },
      ),
    );
  }
}

String _tail(String f) => f.split(RegExp(r'[/\\]')).lastWhere((x) => x.isNotEmpty, orElse: () => f);
String _head(String f) {
  final t = _tail(f);
  return oneLine(literal(f.endsWith(t) ? f.substring(0, f.length - t.length) : f), 60);
}

class _Folders extends StatefulWidget {
  const _Folders({
    required this.at,
    required this.recent,
    required this.onChosen,
    required this.onLook,
  });
  final String at;
  final List<String> recent;
  final ValueChanged<String> onChosen;
  final VoidCallback onLook;
  @override
  State<_Folders> createState() => _FoldersState();
}

class _FoldersState extends State<_Folders> {
  final _text = TextEditingController();
  @override
  void initState() {
    super.initState();
    _text.addListener(() => setState(() {}));
  }

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  String get _words => _text.text.trim();

  /// A path, and not a part of a name.
  bool get _path => RegExp(r'^(/|~|\\|[A-Za-z]:)').hasMatch(_words);
  List<String> get _fit => [
    for (final f in {if (widget.at.isNotEmpty) widget.at, ...widget.recent})
      if (f.toLowerCase().contains(_words.toLowerCase())) f,
  ];

  void _enter() {
    if (_path) {
      widget.onChosen(_words);
    } else if (_fit.firstOrNull case final f?) {
      widget.onChosen(f);
    }
  }

  @override
  Widget build(BuildContext context) {
    final words = _words, path = _path, fit = _fit;
    void down() => FocusScope.of(context).nextFocus();
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowDown): down,
        const SingleActivator(LogicalKeyboardKey.arrowUp): () =>
            FocusScope.of(context).previousFocus(),
      },
      child: Settle(
        // What comes under a pointer by itself is not what is pressed.
        stamp: Object.hash(path, Object.hashAll(fit)),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            AxField(
              label: 'Folder',
              controller: _text,
              placeholder: 'Find a folder, or write its path',
              autofocus: true,
              onSubmitted: (_) => _enter(),
            ),
            const SizedBox(height: 5),
            if (path && !fit.contains(words))
              _Row(
                'Use ${oneLine(literal(words), 80)}',
                icon: AxIcon.folder,
                onPressed: () => widget.onChosen(words),
              ),
            for (final f in fit)
              _Row(
                oneLine(literal(_tail(f)), 60),
                detail: _head(f),
                chosen: f == widget.at,
                icon: AxIcon.folder,
                onPressed: () => widget.onChosen(f),
              ),
            if (fit.isEmpty && !path && words.isNotEmpty)
              Padding(
                padding: const EdgeInsets.fromLTRB(AxSpace.row, 6, AxSpace.row, 6),
                child: Text(
                  'None fits',
                  style: Ax.of(context).type.small.ink(Ax.of(context).colors.ink3),
                ),
              ),
            const Padding(
              padding: EdgeInsets.symmetric(horizontal: AxSpace.row, vertical: 4),
              child: Hairline(),
            ),
            _Row('Choose…', icon: AxIcon.search, onPressed: widget.onLook),
          ],
        ),
      ),
    );
  }
}

class _Row extends StatelessWidget {
  const _Row(
    this.words, {
    required this.icon,
    required this.onPressed,
    this.detail,
    this.chosen = false,
  });
  final String words;
  final String? detail;
  final AxIcon icon;
  final bool chosen;
  final VoidCallback onPressed;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Pressable(
      label: words,
      hint: detail,
      selected: chosen,
      onPressed: onPressed,
      builder: (_, s) => Ground(
        s.hovered || s.focused ? c.hover : null,
        child: ConstrainedBox(
          constraints: BoxConstraints(minHeight: t.density.row),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: AxSpace.row),
            child: Row(
              children: [
                AxGlyph(icon, color: c.ink3),
                const SizedBox(width: 9),
                Expanded(
                  child: Text.rich(
                    TextSpan(
                      text: words,
                      children: [
                        if (detail case final w?)
                          TextSpan(text: '   $w', style: t.type.small.ink(c.ink3)),
                      ],
                    ),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: t.type.ui,
                  ),
                ),
                if (chosen) ...[const SizedBox(width: 8), AxGlyph(AxIcon.check, color: c.liveText)],
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Whether the folder's own settings for a program may take effect (SI-5). Not, unless a person has
/// said so.
class _SettingsKey extends StatelessWidget {
  const _SettingsKey(this.d);
  final StartDraft d;

  @override
  Widget build(BuildContext context) {
    final other = d.delegated;
    final must = d.needsTrust && !d.trust;
    final words = d.trust ? 'Folder settings' : 'No folder settings';
    return AxPopover(
      width: 440,
      anchor: (context, open, toggle) => AxChip(
        label: 'Folder settings: $words',
        words: words,
        icon: must ? AxIcon.warn : AxIcon.file,
        calls: must,
        open: open,
        onPressed: toggle,
      ),
      // It is set while it is open.
      panel: (context, _) => ListenableBuilder(
        listenable: d,
        builder: (context, _) => Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.row, 4, AxSpace.row, AxSpace.row),
          child: OptionLine(
            label: 'Use this folder\'s agent settings',
            note: other == null
                ? 'It is not on this computer any more.'
                : d.needsTrust
                ? '${other.name} cannot be told to ignore them. They can name programs that '
                      'it starts.'
                : 'They can name programs that it starts.',
            value: d.trust,
            onChanged: (v) => d.change(() => d.trust = v),
          ),
        ),
      ),
    );
  }
}
