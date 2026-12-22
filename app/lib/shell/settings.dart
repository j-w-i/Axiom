import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/proto.dart';
import '../patterns/session_panel.dart';
import '../transcript/safe_text.dart';
import '../ui/commands.dart';
import '../ui/controls.dart';
import '../ui/fonts.dart';
import '../ui/overlay.dart';
import '../ui/prefs.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'keys_page.dart';
import 'start.dart';
import 'told.dart';

/// What sends to an agent at work in the other of the two ways.
String otherKeys(Prefs p) {
  final shift = p.enterSends ? '' : (Command.isMac ? '⇧' : 'Shift+');
  return Command.isMac ? '$shift⌘Enter' : 'Ctrl+${shift}Enter';
}

/// What a person chooses about the window.
class SettingsPage extends StatelessWidget {
  const SettingsPage({
    super.key,
    this.limits,
    this.harnesses = const [],
    this.onChoose,
    this.onLook,
    this.texts,
    this.onSchedules,
    this.onUsage,
    this.plans,
    this.notices,
    this.awake,
    this.diagnostics,
    this.sessions,
  });

  /// Shows what starts at a time; null without a host.
  final VoidCallback? onSchedules;

  /// Shows what was used and what it cost; null without a host.
  final VoidCallback? onUsage;

  /// How much of accounts' plans is used; null without a host.
  final Widget? plans;

  /// Whether the computer is kept awake; null without a host.
  final Widget? awake;

  /// How the host is; null without one.
  final Widget? diagnostics;

  /// When sessions are set aside by themselves; null without a host.
  final Widget? sessions;

  /// What the system shows outside the window; null: nothing of this window's.
  final Notices? notices;

  /// Which model writes short texts; null without a host.
  final Widget? texts;

  /// Asks the host for what it keeps everything to; null without a host.
  final Future<List<HostLimit>> Function()? limits;

  /// What can run agents, as the host found them (decision 0023).
  final List<HarnessInfo> harnesses;

  /// Another runs the models of accounts from now on.
  final ValueChanged<String>? onChoose;

  /// The host looks again for what is installed.
  final VoidCallback? onLook;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final p = PrefsScope.of(context), all = PrefsScope.maybeOf(context);
    void set(Prefs v) => all?.value = v;
    Widget row(String name, String? words, Widget control) => Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(name, style: t.type.uiMedium),
              if (words != null) Text(words, style: t.type.label.ink(c.ink3)),
            ],
          ),
        ),
        const SizedBox(width: 16),
        control,
      ],
    );
    Widget choose<T>(String label, List<AxMenuItem<T>> items, T value, ValueChanged<T> f) =>
        AxSelect<T>(label: label, named: false, items: items, value: value, onChanged: f);
    return PageFrame([
      Card([
        row(
          'Appearance',
          null,
          choose(
            'Appearance',
            const [
              AxMenuItem(Look.system, 'System'),
              AxMenuItem(Look.light, 'Light'),
              AxMenuItem(Look.dark, 'Dark'),
            ],
            p.look,
            (v) => set(p.copyWith(look: v)),
          ),
        ),
        row(
          'Zoom',
          [
            'Everything in the window.',
            [
              for (final c in const [Command.zoomIn, Command.zoomOut, Command.zoomReset])
                ?p.keys.labelOf(c),
            ].join(', '),
          ].join(' ').trimRight(),
          choose(
            'Zoom',
            [for (final x in Prefs.zooms) AxMenuItem(x, '${(x * 100).round()}%')],
            p.zoom,
            (v) => set(p.copyWith(zoom: v)),
          ),
        ),
        row(
          'Text size',
          'Icons grow with it.',
          choose(
            'Text size',
            [for (final x in Prefs.sizes) AxMenuItem(x, '${(x * 100).round()}%')],
            p.text,
            (v) => set(p.copyWith(text: v)),
          ),
        ),
        row(
          'Density',
          null,
          choose(
            'Density',
            [
              for (final d in AxDensity.values)
                AxMenuItem(d, '${d.name[0].toUpperCase()}${d.name.substring(1)}'),
            ],
            p.density,
            (v) => set(p.copyWith(density: v)),
          ),
        ),
        row(
          'Code font',
          p.code.isEmpty
              ? 'Of code, diffs, paths and commands. Any that is installed.'
              : hasFamily(p.code)
              ? 'Of code, diffs, paths and commands.'
              : '${oneLine(literal(p.code), 60)} is not installed. ${AxType.literals} is used.',
          SizedBox(
            width: 170,
            child: _CodeFont(
              value: p.code,
              onChanged: (v) => set(p.copyWith(code: v)),
            ),
          ),
        ),
        row(
          'Send with Enter',
          p.enterSends
              ? 'Shift+Enter starts a new line.'
              : 'Enter starts a new line. ${Command.isMac ? '⌘Enter' : 'Ctrl+Enter'} sends.',
          AxSwitch(
            label: 'Send with Enter',
            value: p.enterSends,
            onChanged: (v) => set(p.copyWith(enterSends: v)),
          ),
        ),
        row(
          'While an agent works',
          'When it hears what you send. ${otherKeys(p)} does the other. A harness that takes one '
              'thing at a time hears it after its turn.',
          choose(
            'While an agent works',
            const [AxMenuItem(false, 'Say it now'), AxMenuItem(true, 'After its turn')],
            p.afterTurn,
            (v) => set(p.copyWith(afterTurn: v)),
          ),
        ),
        row(
          'Keep unsent words',
          'What you are writing is there again after the window has closed. It is kept for 30 '
              'days, in a file of your own on this computer.',
          AxSwitch(
            label: 'Keep unsent words',
            value: p.keepDrafts,
            onChanged: (v) => set(p.copyWith(keepDrafts: v)),
          ),
        ),
      ]),
      if (notices case final n?) ...[
        const SizedBox(height: 24),
        Semantics(header: true, child: Text('Notifications', style: t.type.title)),
        const SizedBox(height: 12),
        _Told(n, row: row),
      ],
      if (harnesses.where((h) => h.runsAccounts).toList() case final runs
          when runs.isNotEmpty || texts != null) ...[
        const SizedBox(height: 24),
        Semantics(header: true, child: Text('Agents', style: t.type.title)),
        const SizedBox(height: 12),
        Card([
          if (runs.isNotEmpty)
            row(
              'Runs the models of your accounts',
              'Models of a key or of a server on this computer. Claude Code and Codex run their own.',
              choose(
                'Runs the models of your accounts',
                [for (final h in runs) AxMenuItem(h.id, h.name)],
                runs.firstWhere((h) => h.chosen, orElse: () => runs.first).id,
                (v) => onChoose?.call(v),
              ),
            ),
          if (runs.where((h) => h.chosen && h.program == null).firstOrNull case final h?)
            _Install(h, onLook),
          ?texts,
          if (onSchedules case final f?)
            row(
              'Schedules',
              'The same task every morning, every few hours, or once at a time.',
              AxButton(label: 'Open', onPressed: f),
            ),
          if (onUsage case final f?)
            row(
              'Usage',
              'What agents have used and what it cost, by day, model, account and session.',
              AxButton(label: 'Show usage', onPressed: f),
            ),
        ]),
      ],
      if (sessions case final s?) ...[
        const SizedBox(height: 24),
        Semantics(header: true, child: Text('Sessions', style: t.type.title)),
        const SizedBox(height: 12),
        Card([s]),
      ],
      const SizedBox(height: 24),
      ?plans,
      Semantics(header: true, child: Text('Advanced', style: t.type.title)),
      const SizedBox(height: 12),
      Card([
        row(
          'Choose the harness',
          'Which program runs an agent, beside its model. Otherwise it follows from the model.',
          AxSwitch(
            label: 'Choose the harness',
            value: p.harnesses,
            onChanged: (v) => set(p.copyWith(harnesses: v)),
          ),
        ),
        ?awake,
      ]),
      if (diagnostics case final d?) ...[const SizedBox(height: 18), d],
      if (limits case final f?) ...[const SizedBox(height: 18), _Limits(f)],
      const SizedBox(height: 18),
      const KeysPart(),
    ]);
  }
}

/// The chosen one is not there: how its person installs it. Axiom runs nothing of it.
class _Install extends StatefulWidget {
  const _Install(this.harness, this.onLook);
  final HarnessInfo harness;
  final VoidCallback? onLook;
  @override
  State<_Install> createState() => _InstallState();
}

class _InstallState extends State<_Install> {
  bool _copied = false;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, h = widget.harness;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('${h.name} is not installed', style: t.type.uiMedium),
        Text(
          h.install == null
              ? oneLine(visible(h.problem ?? ''), 200)
              : 'Its own command installs it. Run it in a terminal, then look again.',
          style: t.type.label.ink(c.ink3),
        ),
        if (h.install case final command?) ...[
          const SizedBox(height: 8),
          Row(
            children: [
              Expanded(
                child: Surface(
                  c.block,
                  radius: AxRadius.key,
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                    child: Text(literal(command), style: t.type.codeSmall.ink(c.ink2)),
                  ),
                ),
              ),
              const SizedBox(width: 8),
              AxButton(
                label: _copied ? 'Copied' : 'Copy',
                onPressed: () async {
                  await Clipboard.setData(ClipboardData(text: command));
                  if (mounted) setState(() => _copied = true);
                },
              ),
              const SizedBox(width: 8),
              AxButton(label: 'Look again', tone: AxTone.quiet, onPressed: widget.onLook),
            ],
          ),
        ],
      ],
    );
  }
}

/// What is told outside the window, and whether the system lets it be.
class _Told extends StatefulWidget {
  const _Told(this.notices, {required this.row});
  final Notices notices;
  final Widget Function(String name, String? words, Widget control) row;
  @override
  State<_Told> createState() => _ToldState();
}

class _ToldState extends State<_Told> {
  Allowed? _allowed;

  @override
  void initState() {
    super.initState();
    unawaited(_find(widget.notices.allowed));
  }

  Future<void> _find(Future<Allowed> Function() f) async {
    final a = await f();
    if (mounted) setState(() => _allowed = a);
  }

  /// The system asks its person only once they have chosen to be told.
  void _set(Prefs p, {required bool on}) {
    PrefsScope.maybeOf(context)?.value = p;
    if (on && _allowed == Allowed.unasked) unawaited(_find(widget.notices.ask));
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final p = PrefsScope.of(context);
    final flashes = _allowed == Allowed.flashes;
    final items = [
      const AxMenuItem(Tell.off, 'Off'),
      AxMenuItem(Tell.quiet, flashes ? 'On' : 'Quiet'),
      if (!flashes) const AxMenuItem(Tell.sound, 'With sound'),
    ];
    Widget choose(String label, Tell value, Prefs Function(Tell) f) => AxSelect<Tell>(
      label: label,
      named: false,
      items: items,
      value: flashes && value == Tell.sound ? Tell.quiet : value,
      onChanged: (v) => _set(f(v), on: v != Tell.off),
    );
    final mac = defaultTargetPlatform == TargetPlatform.macOS;
    final on = p.tellNeeds != Tell.off || p.tellDone != Tell.off;
    final (words, act) = switch (_allowed) {
      Allowed.no when on => (
        'The system does not let Axiom show notifications.'
            '${mac ? ' That is changed in System Settings, under Notifications.' : ''}',
        ('Look again', widget.notices.allowed),
      ),
      Allowed.unasked when on => (
        'Nothing is shown until macOS has asked you.',
        ('Ask me now', widget.notices.ask),
      ),
      Allowed.flashes => (
        'On Windows the taskbar flashes. Axiom shows no notifications there.',
        null,
      ),
      Allowed.none when on => ('Nothing on this computer shows notifications.', null),
      _ => (null, null),
    };
    return Card([
      widget.row(
        'When an agent needs you',
        'It asks, failed, has reached a limit or was cut short.',
        choose('When an agent needs you', p.tellNeeds, (v) => p.copyWith(tellNeeds: v)),
      ),
      widget.row(
        'When an agent has finished',
        null,
        choose('When an agent has finished', p.tellDone, (v) => p.copyWith(tellDone: v)),
      ),
      if (!flashes)
        widget.row(
          'Name the session',
          'By its title, which often begins with what you asked. Otherwise its folder is named.',
          AxSwitch(
            label: 'Name the session',
            value: p.tellNames,
            onChanged: (v) => _set(p.copyWith(tellNames: v), on: false),
          ),
        ),
      if (words != null)
        Semantics(
          liveRegion: true,
          child: Row(
            children: [
              Expanded(child: Text(words, style: t.type.label.ink(c.ink2))),
              if (act case (final label, final f)) ...[
                const SizedBox(width: 16),
                AxButton(label: label, onPressed: () => unawaited(_find(f))),
              ],
            ],
          ),
        ),
    ]);
  }
}

/// Taken when it is written, and not letter by letter.
class _CodeFont extends StatefulWidget {
  const _CodeFont({required this.value, required this.onChanged});
  final String value;
  final ValueChanged<String> onChanged;
  @override
  State<_CodeFont> createState() => _CodeFontState();
}

class _CodeFontState extends State<_CodeFont> {
  late final _name = TextEditingController(text: widget.value);
  final _focus = FocusNode(debugLabel: 'code font');

  @override
  void initState() {
    super.initState();
    _focus.addListener(() {
      if (!_focus.hasFocus) _take();
    });
  }

  void _take() {
    final name = Prefs.family(_name.text);
    if (name != widget.value) widget.onChanged(name);
  }

  @override
  void dispose() {
    // The page was left from the middle of it. Nothing is told while the window is being built.
    final name = Prefs.family(_name.text), told = widget.onChanged;
    if (name != widget.value) WidgetsBinding.instance.addPostFrameCallback((_) => told(name));
    _focus.dispose();
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AxField(
    label: 'Code font',
    placeholder: AxType.literals,
    controller: _name,
    focusNode: _focus,
    mono: true,
    sunken: true,
    onSubmitted: (_) => _take(),
  );
}

/// What the host keeps everything to, to be read. It is asked whenever somebody looks.
class _Limits extends StatefulWidget {
  const _Limits(this.ask);
  final Future<List<HostLimit>> Function() ask;
  @override
  State<_Limits> createState() => _LimitsState();
}

class _LimitsState extends State<_Limits> {
  bool _open = false;
  List<HostLimit>? _all;
  String? _problem;

  Future<void> _fold() async {
    setState(() {
      _open = !_open;
      _problem = null;
    });
    if (!_open) return;
    try {
      final all = await widget.ask();
      if (mounted) setState(() => _all = all);
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final all = _all ?? const <HostLimit>[];
    final kinds = {for (final l in all) l.of};
    Widget note(String words, {bool failed = false}) => Semantics(
      liveRegion: true,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(AxSpace.card, 0, AxSpace.card, 4),
        child: Text(words, style: t.type.label.ink(failed ? c.faultText : c.ink3)),
      ),
    );
    Widget row(HostLimit l) => MergeSemantics(
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AxSpace.card, vertical: 5),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(child: Text(oneLine(literal(l.what), 200), style: t.type.ui)),
            const SizedBox(width: 16),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 160),
              child: Text(l.amount, textAlign: TextAlign.end, style: t.type.ui.ink(c.ink3)),
            ),
          ],
        ),
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        PanelHeading('Limits', null, folded: !_open, onFold: () => unawaited(_fold())),
        if (_open) ...[
          if (_problem case final p?)
            note(visible(p), failed: true)
          else if (_all == null)
            note('Asking the host')
          else
            note('What the host keeps agents to. They are not changed here.'),
          if (_problem == null)
            for (final kind in kinds) ...[
              const SizedBox(height: 8),
              PanelGroup(oneLine(literal(kind), 80), null, [
                for (final l in all)
                  if (l.of == kind) row(l),
              ]),
            ],
        ],
      ],
    );
  }
}
