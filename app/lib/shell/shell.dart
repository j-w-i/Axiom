import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' show AppExitResponse;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/filled.dart';
import '../host/host_store.dart';
import '../host/link.dart';
import '../host/proto.dart';
import '../host/search.dart';
import '../host/schedule.dart';
import '../host/session_model.dart';
import '../patterns/agent_bar.dart';
import '../patterns/attached.dart';
import '../patterns/beside.dart';
import '../patterns/context_gauge.dart';
import '../patterns/model_name.dart';
import '../patterns/models.dart';
import '../patterns/session_panel.dart';
import '../transcript/asked.dart';
import '../transcript/find_here.dart';
import '../transcript/safe_text.dart';
import '../transcript/transcript_view.dart';
import '../ui/commands.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/keymap.dart';
import '../ui/overlay.dart';
import '../ui/prefs.dart';
import '../ui/press.dart';
import '../ui/status.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import '../ui/zoom.dart';
import 'allowed.dart';
import 'attach.dart';
import 'awake.dart';
import 'diagnostics.dart';
import 'bring.dart';
import 'browser.dart';
import 'changes.dart';
import 'check.dart';
import 'drafts.dart';
import 'drafts_file.dart';
import 'drop.dart';
import 'find.dart';
import 'gone.dart';
import 'goes_on.dart';
import 'goes_to.dart';
import 'folder.dart';
import 'link_area.dart';
import 'terminal.dart';
import 'texts.dart';
import 'told.dart';
import 'new_session.dart';
import 'schedules.dart';
import 'sessions.dart';
import 'plans.dart';
import 'settings.dart';
import 'start.dart';
import 'talk.dart';
import 'usage_page.dart';
import 'waiting.dart';
import 'window.dart';

/// The application's window, on what the host says. Nothing here is specimen data.
class Shell extends StatefulWidget {
  const Shell(this.store, {super.key, this.titleInset = 0, this.drags, this.kept, this.notices});
  final HostStore store;

  /// Where what is being written outlives the window; without it nothing of it does.
  final DraftsFile? kept;

  /// What tells of something outside the window; null: nobody is told there.
  final Notices? notices;

  /// Folders that are dropped on the window.
  final Drags? drags;

  /// Room for the window's own buttons.
  final double titleInset;
  @override
  State<Shell> createState() => _ShellState();
}

/// What the display shows.
enum _View { work, start, agent, check, accounts, settings, schedules, schedule, bring, usage }

class _ShellState extends State<Shell> with WidgetsBindingObserver {
  String? _agent;
  String? _session;

  /// An agent of a session that is being opened.
  (String, String)? _wanted;

  /// Where it is asked is where it is answered.
  void _answer(Waits w) {
    _toAgent(w.session, w.agent);
    if (widget.store.current?.id != w.session) {
      _do('The session could not be opened', () => widget.store.open(w.session));
    }
  }

  /// Shows an agent, in a session that is open or will be.
  void _toAgent(String session, String agent) => setState(() {
    _view = _View.work;
    // Where the panel would be in front of it.
    if (MediaQuery.sizeOf(context).width < 900) _changing = false;
    if (widget.store.current?.id == session) {
      _agent = agent;
    } else {
      _wanted = (session, agent);
    }
  });

  late final _goes = GoesTo(widget.store);

  /// Goes to what the host found: a session, or the place in it.
  void _toFound(FoundSession h) {
    final p = h.said;
    if (p == null) return _open(h.session);
    _toAgent(h.session, p.agent);
    _do('The session could not be opened', () async {
      if (widget.store.current?.id != h.session) await widget.store.open(h.session);
      if (!mounted) return;
      if (!await _goes(h.session, p)) _say('The place that was found is not there any more');
    });
  }

  _View _view = _View.work;

  /// The panel beside the conversation, as its person wants it, and how wide; null: where there is
  /// room, if there is anything in it.
  bool? _changing;
  (double, double) _sizes = Beside.usual;

  /// Who asks for it sees what there is now.
  void _change(bool v) {
    if (v && _changes?.all != null) unawaited(_changes!.look());
    setState(() => _changing = v);
  }

  final _conversation = GlobalKey();

  /// Whether the panel is shown; null where there is none.
  bool? _panel(BuildContext context) {
    final m = widget.store.current;
    final a = m?.agents[_agent] ?? m?.agents.values.firstOrNull;
    if (m == null || a?.access == null || _view != _View.work || m.fault != null) return null;
    // Of itself where there is room, if there is anything in it.
    return _changing ??
        (MediaQuery.sizeOf(context).width >= _roomy &&
            !a!.apart &&
            (a.plans || _changesOf(m).files.isNotEmpty));
  }

  static const _roomy = 1180.0;
  late final _drafts = Drafts(widget.kept);
  late final _start = _asKept(StartDraft(widget.store));

  /// With what was being written there when the window closed last, and kept from now on.
  StartDraft _asKept(StartDraft d) {
    if (_drafts.start case (final words, final folder)) d.restore(words, folder);
    return d..addListener(() => _drafts.start = (d.say.text, d.folder.text));
  }

  Teller? _teller;

  /// What the window has before its person.
  Sight _sight() {
    final m = widget.store.current;
    final shown = _view == _View.work && m != null;
    return (
      attended: _Display._attended,
      session: shown ? m.id : null,
      agent: shown ? m.agents[_agent]?.id ?? m.agents.keys.firstOrNull : null,
    );
  }

  /// It is asked whether all that were cut short are to go on.
  bool _asksAll = false;
  List<Waits> get _cut => [
    for (final w in widget.store.needs)
      if (w.need == Need.cut && w.run != null) w,
  ];

  Future<void> _goOn(Waits w) async {
    // Its program has forgotten what was said: what can be done is said where it is.
    if (!await goOn(widget.store, w.session, w.agent, w.run!) && mounted) _answer(w);
  }

  void _allGoOn() {
    setState(() => _asksAll = false);
    final all = _cut;
    _do('Not all could go on', () async {
      Object? failed;
      var forgot = 0;
      // One after another: each asks a person whether its program may start.
      for (final w in all) {
        try {
          if (!await goOn(widget.store, w.session, w.agent, w.run!)) forgot++;
        } on Object catch (e) {
          failed ??= e;
        }
      }
      if (failed != null) throw failed;
      if (forgot > 0) {
        _say(
          '${AllGoOn.agents(forgot)} cannot take up what was said before. Open them to begin again.',
        );
      }
    });
  }

  /// Another agent for a session, while it is set up.
  StartDraft? _more;

  /// One that is to check another's work, beside it: what was written for either is kept.
  CheckDraft? _checks;

  /// Has another agent look over what [a] did, as it is now: in its copy, or in the folder as the
  /// panel compares it.
  void _check(SessionModel m, AgentModel a) => _do('It cannot be checked', () async {
    final Work w;
    if (a.apart) {
      final c = await widget.store.copyChanges(m.id, a.id);
      w = Work(
        a.id,
        a.name,
        Work.toldTo(a),
        [
          for (final f in c.files)
            if (f.kept == null) ?f.diff,
        ].join('\n'),
        [for (final f in c.files) f.path],
        whole: c.whole,
        apart: true,
      );
    } else {
      final now = _changesOf(m);
      await now.look();
      final c = now.all;
      if (c == null || now.problem != null) throw LinkClosed(now.problem ?? 'nothing is known');
      w = Work(
        a.id,
        a.name,
        Work.toldTo(a),
        // What is protected or kept from agents goes to no model: it is named.
        Work.only(c.diff, {
          for (final f in c.files)
            if (f.kept == null) f.path,
        }),
        [for (final f in c.files) f.path],
        repository: now.shown ?? '',
        whole: c.whole,
      );
    }
    if (!mounted || !identical(m, widget.store.current)) return;
    if (w.files.isEmpty) throw const LinkClosed('nothing has changed');
    final was = _checks;
    _checks = CheckDraft(
      widget.store,
      w,
      into: m.id,
      by: a.execution.harness,
      names: {for (final x in m.agents.values) x.name},
    )..folder.text = m.workspace ?? '';
    _show(_View.check);
    // It is on the screen for this frame still.
    if (was != null) WidgetsBinding.instance.addPostFrameCallback((_) => was.dispose());
  });

  void _addAgent(String session) {
    if (_more?.into != session) {
      _more?.dispose();
      _more = StartDraft(widget.store, into: session)
        ..folder.text = widget.store.current?.workspace ?? '';
    }
    _show(_View.agent);
  }

  /// A schedule, while it is set up. A new one is kept as it was left, also while another is changed.
  ScheduleDraft? get _schedule => _changed ?? _planned;
  ScheduleDraft? _planned, _changed;

  void _setSchedule(ScheduleInfo? k) {
    _drop(_changed);
    // It may have been saved after its page was left.
    if (_planned?.saved ?? false) _drop(_planned);
    if (k == null) {
      _planned ??= ScheduleDraft(widget.store);
    } else {
      _changed = ScheduleDraft(widget.store, was: k);
    }
    _show(_View.schedule);
  }

  void _drop(ScheduleDraft? d) {
    if (d == null) return;
    if (identical(d, _changed)) _changed = null;
    if (identical(d, _planned)) _planned = null;
    // The page that shows it listens until the next frame.
    WidgetsBinding.instance.addPostFrameCallback((_) => d.dispose());
  }

  /// Where its person was last is where the window opens, once.
  bool _opened = false;
  void _begin(HostStore s) {
    if (_opened || s.phase != HostPhase.connected) return;
    if (s.current != null || _view != _View.work) {
      _opened = true;
      return;
    }
    final last = s.sessions.where((x) => !x.arranged.away).firstOrNull;
    if (last == null) return;
    _opened = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && s.current == null) {
        _do('The session could not be opened', () => s.open(last.id));
      }
    });
  }

  /// What a key was pressed for and did not come about, or what is to be known of what did.
  String? _failed;
  bool _well = false;
  Timer? _forget;

  void _show(_View v) => setState(() => _view = v);

  /// The list beside the display, as its person wants it.
  bool _list = true;
  bool _finding = false;

  /// What the search looks through in place of everything: what an agent was asked.
  List<Found>? _prompts;

  /// The search goes, and the next one is of everything.
  void _found() {
    _finding = false;
    _prompts = null;
  }

  void _amongPrompts(AgentModel a) {
    final all = promptsOf(a), n = all.length;
    setState(() {
      _finding = true;
      _prompts = [
        for (var k = n - 1; k >= 0 && k >= n - 500; k--)
          Found(
            promptLine(all[k]),
            () {
              _show(_View.work);
              // From another page the conversation is there with the next frame.
              WidgetsBinding.instance.addPostFrameCallback((_) => goToPrompt(a, all[k]));
            },
            detail: all[k].name.isEmpty ? null : literal(all[k].name),
            keys: '${k + 1} of $n',
          ),
      ];
    });
  }

  /// What has changed in the open session's folder.
  FolderChanges? _changes;
  FolderChanges _changesOf(SessionModel m) {
    if (!identical(_changes?.session, m)) {
      _changes?.dispose();
      _changes = FolderChanges(widget.store, m);
    }
    return _changes!;
  }

  /// What is read, found or searched for in the open session's folder.
  FolderLook? _look;
  FolderLook _lookOf(SessionModel m) {
    if (_look?.session != m.id) {
      // What is on the screen still listens to the one before, until the next frame.
      final was = _look;
      if (was != null) WidgetsBinding.instance.addPostFrameCallback((_) => was.dispose());
      _look = FolderLook(widget.store, m.id);
    }
    return _look!;
  }

  /// Runs the open session's folder's command [n], from 1, in a new terminal there.
  bool _command(int n) {
    final m = widget.store.current;
    final all = widget.store.folderAt(m?.workspace ?? '')?.commands ?? const <FolderCommand>[];
    final c = all.where((c) => c.key == n).firstOrNull ?? (n <= all.length ? all[n - 1] : null);
    if (m == null || c == null || !Terminals.made) return false;
    _inFolder((l) {
      _do('The command could not be run', () async {
        l.showTerminal(await widget.store.openTerminal(m.id, 100, 30, command: c.command));
      });
    });
    return true;
  }

  /// The panel shows a file, a search or the box to find one in.
  void _inFolder(void Function(FolderLook) f) {
    final m = widget.store.current;
    if (m == null || m.workspace == null) return;
    final a = m.agents[_agent] ?? m.agents.values.firstOrNull;
    final l = _lookOf(m)..agent = a?.apart ?? false ? a!.id : null;
    f(l);
    _change(true);
  }

  /// Back from a page to what was shown before it.
  void _back() => _show(_View.work);

  void _startIn(String? folder) {
    // Of what is open, unless something is being written already.
    final at = folder ?? (_start.say.text.trim().isEmpty ? widget.store.current?.workspace : null);
    if (at != null) _start.folder.text = at;
    _show(_View.start);
  }

  /// The folder whose earlier conversations are brought in.
  String? _from;
  void _bringIn(String? folder) {
    _from = folder;
    _show(_View.bring);
  }

  final _commands = Commands();
  Keymap get _keys => PrefsScope.maybeOf(context)?.value.keys ?? const Keymap();

  /// What its person does with the sessions themselves.
  late final _desk = Desk(widget.store, say: _say);

  /// Of the row that has the keyboard, or of the open one: where its name stands.
  void _name() {
    final id = Desk.at ?? widget.store.current?.id;
    if (id != null) _desk.name(id);
  }

  /// Another session: the one so far from the open one in the list, around its end.
  void _by(int d) {
    final all = sessionOrder(widget.store);
    if (all.isEmpty) return;
    final at = all.indexOf(widget.store.current?.id ?? '');
    _open(all[at < 0 ? (d > 0 ? 0 : all.length - 1) : (at + d) % all.length]);
  }

  /// What has waited longest after the one that is shown.
  void _nextRequest() {
    final all = needsOf(widget.store).where((w) => w.open).toList();
    if (all.isEmpty) return;
    final m = widget.store.current;
    final agent = _agent ?? m?.agents.keys.firstOrNull;
    final at = all.lastIndexWhere((w) => w.session == m?.id && w.agent == agent);
    _answer(all[(at + 1) % all.length]);
  }

  void _prefs(Prefs Function(Prefs) f) {
    final all = PrefsScope.maybeOf(context);
    if (all != null) all.value = f(all.value);
  }

  bool _run(Command c) {
    switch (c) {
      case Command.start:
        _startIn(null);
      case Command.find:
        setState(() {
          _finding = !_finding;
          _prompts = null;
        });
      case Command.accounts:
        _show(_View.accounts);
      case Command.settings:
        _show(_View.settings);
      case Command.zoomIn:
        _prefs((p) => p.zoomed(1));
      case Command.zoomOut:
        _prefs((p) => p.zoomed(-1));
      case Command.zoomReset:
        _prefs((p) => p.copyWith(zoom: 1));
      case Command.larger:
        _prefs((p) => p.sized(1));
      case Command.smaller:
        _prefs((p) => p.sized(-1));
      case Command.usual:
        _prefs((p) => p.copyWith(text: 1));
      case Command.panel:
        if (_panel(context) case final open?) _change(!open);
      case Command.list:
        setState(() => _list = !_list);
      case Command.goToFile:
        _inFolder((l) => l.find(!l.finding));
      case Command.searchFiles:
        _inFolder((l) => l.search(!l.searching));
      case Command.next:
        _by(1);
      case Command.previous:
        _by(-1);
      case Command.request:
        _nextRequest();
      case Command.area:
        _commands.area();
      case Command.areaBack:
        _commands.area(back: true);
      case Command.rename:
        if (OwnKeys.taken) return false;
        _name();
      case Command.undo:
        // What is written has an undo of its own.
        if (_desk.undone == null || OwnKeys.written) return false;
        unawaited(_desk.undo());
      case Command.stop ||
          Command.findHere ||
          Command.model ||
          Command.access ||
          Command.allow ||
          Command.deny ||
          Command.suggest ||
          Command.askedBefore ||
          Command.askedNext ||
          Command.terminalUp ||
          Command.terminalDown ||
          Command.terminalTop ||
          Command.terminalEnd ||
          Command.terminalNext ||
          Command.terminalPrevious ||
          Command.terminalCopy:
        // Of what is on the screen. Nothing there: it is nobody's.
        return _commands.run(c);
    }
    return true;
  }

  /// The window's own keys, wherever the keyboard is. What it takes nobody else is given.
  bool _key(KeyEvent e) {
    // Held down it says itself again, to nobody either.
    final again = e is KeyRepeatEvent && e.physicalKey == _took?.physicalKey;
    if (e is KeyDownEvent) _took = null;
    if (!again && !_pressed(e)) return false;
    _took = e;
    return true;
  }

  KeyEvent? _took;
  KeyEventResult _after(KeyEvent e) =>
      identical(e, _took) ? KeyEventResult.handled : KeyEventResult.ignored;

  bool _pressed(KeyEvent e) {
    if (e is! KeyDownEvent || OwnKeys.keep(e)) return false;
    // Nothing else is done while it is asked whether a session is to go.
    if (_desk.deleting != null) return false;
    // Where the window's keys go with Control, a letter with it alone is a program's in a terminal:
    // Control-D ends a shell, and does not put the panel away.
    if (!Command.isMac && TerminalView.hasKeyboard) {
      final k = HardwareKeyboard.instance, label = e.logicalKey.keyLabel;
      final letter = label.length == 1 && label.toUpperCase() != label.toLowerCase();
      if (letter && k.isControlPressed && !k.isShiftPressed && !k.isAltPressed) return false;
    }
    if (Keymap.place(e) case final n? when !_finding) {
      final all = sessionOrder(widget.store);
      if (n > all.length) return false;
      _open(all[n - 1]);
      return true;
    }
    if (commandKey(e) case final n? when !_finding) return _command(n);
    final c = _keys.pressed(e);
    if (c == null) return false;
    // Nothing is decided on from under the search.
    if (_finding && c != Command.find) return false;
    if (c.ofTerminal && !TerminalView.hasKeyboard) return false;
    return _run(c);
  }

  List<Found> _everything(HostStore s) => [
    for (final (c, icon) in [
      (Command.start, AxIcon.plus),
      (Command.accounts, AxIcon.account),
      (Command.settings, AxIcon.list),
    ])
      Found(c.label, () => _run(c), icon: icon, keys: _keys.labelOf(c)),
    Found('Schedules', () => _show(_View.schedules), icon: AxIcon.clock),
    Found('Usage', () => _show(_View.usage), detail: 'and what it cost', icon: AxIcon.list),
    Found('New schedule', () => _setSchedule(null), icon: AxIcon.clock),
    Found(
      'Bring in earlier conversations',
      () => _bringIn(s.current?.workspace),
      detail: 'of Claude Code or Codex',
      icon: AxIcon.chat,
    ),
    if (s.current case final m?) ...[
      if (m.agents[_agent] ?? m.agents.values.firstOrNull case final a?
          when a.items.any((i) => i.kind == ItemKind.prompt))
        Found(
          'Prompts in this conversation',
          () => _amongPrompts(a),
          detail: oneLine(literal(a.name), 40),
          icon: AxIcon.chat,
        ),
      if (m.agents[_agent] ?? m.agents.values.firstOrNull case final a?
          when m.workspace != null && a.access != null && !a.loop)
        Found(
          'Have the work of ${oneLine(literal(a.name), 40)} checked',
          () => _check(m, a),
          detail: 'by another agent',
          icon: AxIcon.search,
        ),
      if (m.workspace != null)
        Found(
          'Add an agent',
          () => _addAgent(m.id),
          detail: oneLine(m.title, 60),
          icon: AxIcon.plus,
        ),
      for (final a in m.agents.values)
        Found(
          oneLine(literal(a.name), 40),
          () => setState(() {
            _agent = a.id;
            _view = _View.work;
          }),
          detail: oneLine(m.title, 60),
          mark: markOf(a.execution.provider, a.execution.model, a.execution.harness),
        ),
    ],
    for (final x in s.sessions)
      Found(
        oneLine(x.title, 80),
        () => _open(x.id),
        detail: x.workspace == null ? null : folderName(x.workspace!),
      ),
    if (_cut case final all when all.isNotEmpty)
      Found(
        'Continue all that was cut short',
        () => setState(() => _asksAll = true),
        detail: AllGoOn.agents(all.length),
        icon: AxIcon.more,
      ),
    // A yes is said where the question is, not from a list.
    for (final c in Command.values)
      if (switch (c) {
        Command.panel => _panel(context) != null,
        Command.goToFile || Command.searchFiles => s.current?.workspace != null,
        Command.list ||
        Command.zoomIn ||
        Command.zoomOut ||
        Command.zoomReset ||
        Command.larger ||
        Command.smaller ||
        Command.usual => true,
        Command.next || Command.previous => s.sessions.length > 1,
        Command.request => needsOf(s).any((w) => w.open),
        Command.rename => s.current != null,
        Command.undo => _desk.undone != null,
        Command.stop ||
        Command.findHere ||
        Command.model ||
        Command.access ||
        Command.askedBefore ||
        Command.askedNext => _commands.can(c),
        _ when c.ofTerminal => _commands.can(c),
        _ => false,
      })
        Found(
          c == Command.undo ? 'Undo: ${_desk.undone!.words}' : c.label,
          // The search has the keyboard still, and nothing is being written.
          c == Command.undo ? () => unawaited(_desk.undo()) : () => _run(c),
          icon: AxIcon.more,
          keys: _keys.labelOf(c),
        ),
    if (s.sessions.where((x) => x.id == s.current?.id).firstOrNull case final x?)
      for (final (label, act) in _acts(x))
        Found(label, act, detail: oneLine(x.title, 60), icon: AxIcon.more),
  ];

  /// What can be done with the open session, from the search.
  List<(String, VoidCallback)> _acts(SessionInfo x) => [
    if (x.arranged.aside != null)
      ('Bring this session back', () => unawaited(_desk.back(x.id)))
    else if (x.arranged.snoozed)
      ('Wake this session', () => unawaited(_desk.wake(x.id)))
    else ...[
      x.arranged.pinned
          ? ('Unpin this session', () => unawaited(_desk.pin(x.id, on: false)))
          : ('Pin this session', () => unawaited(_desk.pin(x.id, on: true))),
      ('Set this session aside', () => unawaited(_desk.aside(x.id))),
    ],
    ('Delete this session…', () => _desk.delete(x)),
  ];

  void _open(String id) {
    _wanted = null;
    _show(_View.work);
    if (widget.store.current?.id == id) return;
    _do('The session could not be opened', () => widget.store.open(id));
  }

  void _do(String what, Future<void> Function() f) {
    _say(null);
    unawaited(f().catchError((Object e) => _say('$what: ${wordsOf(e)}')));
  }

  void _say(String? failed, {bool well = false}) {
    _forget?.cancel();
    if (!mounted) return;
    setState(() {
      _failed = failed;
      _well = well;
    });
    if (failed != null) _forget = Timer(const Duration(seconds: 15), () => _say(null));
  }

  /// A folder that was asked for from outside: a session could begin there, and nothing does.
  void _folder(String path) {
    if (!mounted) return;
    setState(_found);
    _startIn(path);
  }

  /// The open session was deleted in another window.
  void _deleted(String session, String title) {
    if (!mounted) return;
    _drafts.forget(session);
    final name = oneLine(title, 60);
    _say('${name.isEmpty ? 'The session' : '“$name”'} was deleted in another window');
  }

  /// The same with words for its box: they are shown there, and its person sends them or does not.
  void _filled(String path, Filled words) {
    if (!mounted) return;
    setState(_found);
    _start.handed.take(path, words);
    _show(_View.start);
  }

  /// The folder that is held over the window.
  String? _over;
  void _held(String? folder) => mounted ? setState(() => _over = folder) : null;

  /// Where a file that is dropped now would go; null: nothing is being written that could take it.
  Enclosures? _enclosures() {
    if (widget.store.phase != HostPhase.connected) return null;
    final m = widget.store.current;
    switch (_view) {
      case _View.start:
        return _start.enclosed;
      case _View.agent:
        return _more?.into == m?.id ? _more?.enclosed : null;
      case _View.work:
        final a = m?.agents[_agent] ?? m?.agents.values.firstOrNull;
        if (m == null) return _start.enclosed;
        return a == null || a.access == null || a.loop ? null : _drafts.of(m.id, a.id).enclosed;
      case _:
        return null;
    }
  }

  int _drops = 0;
  Future<void> _dropped(List<String> paths) async {
    final n = ++_drops;
    _held(null);
    if (_enclosures() case final to? when paths.isNotEmpty) {
      final files = await filesOf(paths);
      if (!mounted || n != _drops) return;
      if (files.isNotEmpty) return to.files(widget.store, files);
    }
    final d = await whatWasDropped(paths);
    // Another has been dropped meanwhile.
    if (!mounted || n != _drops) return;
    if (d.folder case final f?) _folder(f);
    _say(d.words, well: d.folder != null);
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    HardwareKeyboard.instance.addHandler(_key);
    FocusManager.instance.addEarlyKeyEventHandler(_after);
    widget.store
      ..onFolder = _folder
      ..onFilled = _filled
      ..onDeleted = _deleted;
    widget.drags?.listen(
      over: _held,
      out: () => _held(null),
      dropped: (paths) => unawaited(_dropped(paths)),
    );
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _drafts.keep(PrefsScope.of(context).keepDrafts);
    final prefs = PrefsScope.maybeOf(context);
    if (widget.notices case final n? when prefs != null) {
      _teller ??= Teller(
        widget.store,
        n,
        prefs,
        sight: _sight,
        onAnswer: (w) {
          if (mounted) _answer(w);
        },
      );
    }
  }

  /// The system asks whether the window may go.
  @override
  Future<AppExitResponse> didRequestAppExit() async {
    _drafts.flushNow();
    return AppExitResponse.exit;
  }

  /// What came meanwhile is before its person now.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    switch (state) {
      case AppLifecycleState.resumed:
        break;
      case AppLifecycleState.inactive:
        unawaited(_drafts.flush());
      // It may never be heard of again.
      case AppLifecycleState.hidden || AppLifecycleState.paused || AppLifecycleState.detached:
        _drafts.flushNow();
    }
    if (state != AppLifecycleState.resumed || !mounted) return;
    widget.store.looked();
    setState(() {});
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    HardwareKeyboard.instance.removeHandler(_key);
    FocusManager.instance.removeEarlyKeyEventHandler(_after);
    widget.store
      ..onFolder = null
      ..onFilled = null
      ..onDeleted = null;
    widget.drags?.stop();
    _teller?.dispose();
    _changes?.dispose();
    _look?.dispose();
    _forget?.cancel();
    _goes.leave();
    _desk.dispose();
    _drafts.dispose();
    _start.dispose();
    _more?.dispose();
    _checks?.dispose();
    _planned?.dispose();
    _changed?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return CommandScope(
      _commands,
      child: ColoredBox(
        color: c.chassis.fill,
        child: ListenableBuilder(
          listenable: Listenable.merge([widget.store, _desk]),
          builder: (context, _) {
            final s = widget.store;
            _begin(s);
            // An agent is chosen within its session only.
            if (_session != s.current?.id) {
              _session = s.current?.id;
              _agent = switch (_wanted) {
                (final session, final agent) when session == _session => agent,
                _ => null,
              };
              _wanted = null;
            }
            final stale = s.phase != HostPhase.connected;
            // With nothing to go back to, one begins.
            final view =
                _view == _View.work &&
                    s.phase == HostPhase.connected &&
                    s.current == null &&
                    s.sessions.isEmpty
                ? _View.start
                : _view;
            final width = MediaQuery.sizeOf(context).width;
            // The window's own buttons stay as large as they are.
            final inset = widget.titleInset / Zoom.of(context);
            final narrow = width < 860, beside = !narrow && _list;
            Widget panelKey() => ListenableBuilder(
              listenable: Listenable.merge([
                if (s.current case final m?) ...[m, _changesOf(m), ...m.agents.values],
              ]),
              builder: (context, _) {
                final open = _panel(context);
                return PanelKey(
                  open: open ?? false,
                  shortcut: Keymap.of(context).labelOf(Command.panel),
                  onPressed: open == null ? null : () => _change(!open),
                );
              },
            );
            Widget side([VoidCallback? close]) => _Side(
              store: s,
              desk: _desk,
              inset: inset,
              agent: _agent,
              view: view,
              close: close,
              onAgent: (id) => setState(() {
                _agent = id;
                _view = _View.work;
              }),
              onAddAgent: () => _addAgent(s.current!.id),
              onStart: _startIn,
              onBring: _bringIn,
              onFind: () => setState(() => _finding = true),
              onSettings: () => _show(_View.settings),
              onAccounts: () => _show(_View.accounts),
              onSchedules: () => _show(_View.schedules),
              onHide: () => setState(() => _list = false),
              onAnswer: _answer,
              onGoOn: (w) => _do('It could not go on', () => _goOn(w)),
              onOpen: _open,
            );
            final page = switch (view) {
              _View.start => 'New session',
              _View.agent => 'New agent',
              _View.check => 'New check',
              _View.accounts => 'Accounts',
              _View.settings => 'Settings',
              _View.schedules => 'Schedules',
              _View.schedule => _schedule?.was == null ? 'New schedule' : 'Edit schedule',
              _View.bring => 'Earlier conversations',
              _View.usage => 'Usage',
              _View.work => null,
            };
            // What is said of the host goes before anything else.
            final (problem, well) = switch (s) {
              _ when stale && s.phase != HostPhase.starting => (
                s.binary == null && s.current == null
                    ? 'axiom-host was not found beside the application'
                    : 'The host is not answering. Trying again.',
                false,
              ),
              HostStore(:final damaged?) => (
                'The journal is damaged: ${oneLine(damaged, 200)}',
                false,
              ),
              _ => (_failed == null ? null : oneLine(_failed!, 200), _well),
            };
            final onList = beside || narrow ? null : () => setState(() => _list = true);
            // Where there is no list to say it in.
            final undone = beside ? null : _desk.undone;
            final banner = problem == null
                ? undone == null || narrow
                      ? null
                      : Padding(
                          padding: EdgeInsets.fromLTRB(
                            inset + AxSpace.edge - AxSpace.row,
                            10,
                            AxSpace.edge,
                            0,
                          ),
                          child: UndoLine(_desk, undone),
                        )
                : _Banner(
                    problem,
                    well: well,
                    inset: beside ? AxSpace.gutter : inset + AxSpace.edge,
                  );
            final content = switch (s) {
              // Kept while the host is away: what was written is not lost.
              _ when view == _View.start => StartPage(
                _start,
                onStarted: (_) => _show(_View.work),
                onAccounts: () => _show(_View.accounts),
                onBring: () => _bringIn(wholePath(_start.folder.text.trim())),
                onCancel: s.current == null ? null : _back,
              ),
              // Only while its session is the one that is open.
              _ when _view == _View.agent && _more?.into == s.current?.id => StartPage(
                _more!,
                key: ObjectKey(_more),
                onStarted: (_) => setState(() {
                  _agent = _more!.last;
                  _view = _View.work;
                }),
                onAccounts: () => _show(_View.accounts),
                onCancel: _back,
              ),
              _ when _view == _View.check && _checks?.into == s.current?.id => StartPage(
                _checks!,
                key: ObjectKey(_checks),
                onStarted: (_) => setState(() {
                  _agent = _checks!.last;
                  _view = _View.work;
                }),
                onAccounts: () => _show(_View.accounts),
                onCancel: _back,
              ),
              _ when _view == _View.settings => SettingsPage(
                limits: widget.store.limits,
                harnesses: widget.store.harnesses,
                onChoose: (id) =>
                    unawaited(widget.store.chooseHarness(id).catchError((Object _) {})),
                onLook: () => unawaited(widget.store.loadHarnesses().catchError((Object _) {})),
                texts: TextsChoice(widget.store),
                sessions: AsideChoice(widget.store),
                notices: widget.notices,
                awake: AwakeChoice(widget.store),
                diagnostics: DiagnosticsPart(widget.store),
                plans: PlansPart(widget.store, known: true),
                onSchedules: () => _show(_View.schedules),
                onUsage: () => _show(_View.usage),
              ),
              _ when _view == _View.usage => UsagePage(s),
              _ when _view == _View.schedules => SchedulesPage(
                s,
                onNew: () => _setSchedule(null),
                onEdit: _setSchedule,
                onOpen: _open,
              ),
              _ when _view == _View.schedule && _schedule != null => StartPage(
                _schedule!,
                key: ObjectKey(_schedule),
                onStarted: (_) {
                  _drop(_schedule);
                  _show(_View.schedules);
                },
                onAccounts: () => _show(_View.accounts),
                onCancel: () => _show(_View.schedules),
              ),
              _ when _view == _View.accounts => AccountsPage(
                s,
                onDone: () => _show(s.current == null ? _View.start : _View.work),
              ),
              _ when _view == _View.bring => BringPage(
                s,
                folder: _from,
                key: ValueKey(('bring', _from)),
                onOpen: _open,
                onDone: () => _show(s.current == null ? _View.start : _View.work),
              ),
              HostStore(phase: HostPhase.starting, current: null) => const _Word(
                'Starting the host',
              ),
              HostStore(phase: HostPhase.unreachable, current: null) => _Word(
                'The host is not answering',
                detail: s.problem,
              ),
              HostStore(current: final m?) => _Display(
                s,
                m,
                desk: _desk,
                agent: _agent,
                stale: stale,
                drafts: _drafts,
                changes: _changesOf(m),
                look: _lookOf(m),
                onPath: (path, line, agent) =>
                    _inFolder((l) => unawaited(l.read(path, line: line, agent: agent))),
                onChanges: () => _inFolder((l) => l.clear()),
                onClose: () => _change(false),
                panelKey: panelKey,
                open: () => _panel(context) ?? false,
                sizes: _sizes,
                onSizes: (v) => setState(() => _sizes = v),
                conversation: _conversation,
                looks: width >= _roomy,
                banner: banner,
                onList: onList,
                inset: beside ? AxSpace.gutter : inset + AxSpace.edge,
                alone: !beside && !narrow,
                small: narrow,
                onAgain: () => _do('The session could not be opened', () => s.open(m.id)),
                onStop: (run) => _do('It could not be stopped', () => s.cancel(m.id, run)),
                onCheck: (a) => _check(m, a),
                onAgent: (id) => setState(() => _agent = id),
              ),
              _ => _Word('Choose a session', action: ('New session', () => _startIn(null))),
            };
            final window = Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (beside)
                  SizedBox(
                    width: width < 1080 ? 228 : 264,
                    child: CommandArea(0, child: FocusTraversalGroup(child: side())),
                  ),
                Expanded(
                  // Kept when the window is made wider or narrower.
                  key: const ValueKey('display'),
                  child: FocusTraversalGroup(
                    child: _DropPlace(
                      _over,
                      padding: EdgeInsets.fromLTRB(beside ? 0 : 8, 8, 8, 8),
                      child: page == null && s.current != null && !narrow
                          ? content
                          : AxCanvas(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.stretch,
                                children: [
                                  if (!narrow) ?banner,
                                  MoveArea(
                                    child: Container(
                                      height: 44,
                                      padding: const EdgeInsets.only(bottom: 8),
                                      child: _Strip(
                                        problem: narrow ? problem : null,
                                        well: well,
                                        page: page,
                                        session: s.current,
                                        desk: _desk,
                                        inset: beside ? 0 : inset,
                                        needs: needsOf(s),
                                        list: narrow
                                            ? (close) => ListOver(_desk, child: side(close))
                                            : null,
                                        onList: onList,
                                        onAnswer: _answer,
                                        onStart: () => _startIn(null),
                                        onLeave: switch (_view) {
                                          _View.start when s.current != null => _back,
                                          _View.agent ||
                                          _View.check ||
                                          _View.schedules ||
                                          _View.settings ||
                                          _View.usage ||
                                          _View.bring when s.current != null => _back,
                                          _View.schedule => () => _show(_View.schedules),
                                          _View.usage => () => _show(_View.settings),
                                          _ => null,
                                        },
                                        onAccounts: () => _show(_View.accounts),
                                        onFind: () => setState(() => _finding = true),
                                      ),
                                    ),
                                  ),
                                  if (narrow)
                                    if (undone case final u?)
                                      Padding(
                                        padding: const EdgeInsets.fromLTRB(
                                          AxSpace.gutter - AxSpace.row,
                                          0,
                                          AxSpace.edge,
                                          8,
                                        ),
                                        child: UndoLine(_desk, u),
                                      ),
                                  Expanded(
                                    child: page == null ? content : CommandArea(1, child: content),
                                  ),
                                ],
                              ),
                            ),
                    ),
                  ),
                ),
              ],
            );
            return Stack(
              children: [
                Positioned.fill(
                  child: ExcludeFocus(
                    excluding: _finding || _desk.deleting != null,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Expanded(child: window),
                        if (_asksAll && _cut.isNotEmpty)
                          AllGoOn(
                            _cut.length,
                            onYes: _allGoOn,
                            onNo: () => setState(() => _asksAll = false),
                          ),
                      ],
                    ),
                  ),
                ),
                if (_finding)
                  Positioned.fill(
                    child: GivesFocusBack(
                      child: SearchBox(
                        key: ValueKey(_prompts == null),
                        all: _prompts ?? _everything(s),
                        among: _prompts == null
                            ? 'Search sessions and actions'
                            : 'Search the prompts of this conversation',
                        search: _prompts == null && s.phase == HostPhase.connected
                            ? s.search
                            : null,
                        known: {for (final x in s.sessions) x.id},
                        onSession: _toFound,
                        onClose: () => setState(_found),
                      ),
                    ),
                  ),
                if (_desk.deleting case final x?)
                  Positioned.fill(
                    child: GivesFocusBack(
                      child: DeleteSession(
                        s,
                        x,
                        key: ValueKey(('delete', x.id)),
                        onGone: () => _drafts.forget(x.id),
                        onClose: () => _desk.delete(null),
                      ),
                    ),
                  ),
              ],
            );
          },
        ),
      ),
    );
  }
}

/// What the window shows; while a folder is held over the window, where it would go.
class _DropPlace extends StatelessWidget {
  const _DropPlace(this.folder, {required this.padding, required this.child});
  final String? folder;
  final EdgeInsets padding;
  final Widget child;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Stack(
      fit: StackFit.expand,
      children: [
        Padding(padding: padding, child: child),
        IgnorePointer(
          child: AnimatedSwitcher(
            duration: reducedMotion(context) ? Duration.zero : AxMotion.fade,
            child: folder == null
                ? const SizedBox.expand()
                : Padding(
                    padding: padding,
                    child: AxCanvas(
                      child: Center(
                        child: Semantics(
                          liveRegion: true,
                          child: Padding(
                            padding: const EdgeInsets.all(AxSpace.gutter),
                            child: Column(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                Text(
                                  'New session in ${folderName(folder!)}',
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                  textAlign: TextAlign.center,
                                  style: t.type.heading,
                                ),
                                const SizedBox(height: 6),
                                Text(
                                  'Drop the folder here. Nothing starts by itself.',
                                  textAlign: TextAlign.center,
                                  style: t.type.label.ink(c.ink3),
                                ),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
          ),
        ),
      ],
    );
  }
}

AgentState phaseOf(AgentPhase p) => switch (p) {
  AgentPhase.running => AgentState.running,
  AgentPhase.asking => AgentState.asking,
  AgentPhase.paused => AgentState.paused,
  AgentPhase.done => AgentState.done,
  AgentPhase.failed => AgentState.failed,
  AgentPhase.waiting || AgentPhase.unknown => AgentState.waiting,
};

Provenance provenanceOf(Known k) => switch (k) {
  Known.reported => Provenance.reported,
  Known.measured => Provenance.measured,
  Known.estimated => Provenance.estimated,
  Known.unknown => Provenance.unknown,
};

String _upper(String s) => s.isEmpty ? s : s[0].toUpperCase() + s.substring(1);

/// What a call is doing: never by the tool's own name alone, if it is one that is known.
String toolWords(ItemModel i) {
  final tool = i.name.toLowerCase();
  final verbs = ToolRow.verbs(tool);
  final verb = verbs == null
      ? _upper(oneLine(literal(i.name), 40))
      : i.open
      ? verbs.$1
      : verbs.$2;
  if (const {'delegate', 'agent', 'task'}.contains(tool)) return verb;
  String about;
  if (ToolRow.isPatch(tool)) {
    final n = ToolRow.patched(i).length;
    about = n == 0 ? '' : (n == 1 ? '1 file' : '$n files');
  } else {
    about = ToolRow.detailOf(i.args).trim();
    if (!about.contains(' ') && about.contains('/')) {
      about = about.split('/').lastWhere((x) => x.isNotEmpty, orElse: () => about);
    }
    about = oneLine(literal(about), 40);
  }
  return about.isEmpty ? verb : '$verb $about';
}

/// The second line of an agent's row: what it wants, how it ended, or what it is doing.
ActivityView? _activity(AgentModel a, HostStore s) {
  final asks = s.current?.requests.values
      .where((r) => r.opened.agent == a.id && r.opened.answerable == Answerable.live)
      .firstOrNull;
  if (asks != null) {
    return ActivityView(AxIcon.shield, _upper(oneLine(literal(asks.opened.what), 60)));
  }
  if (s.current?.questions.values.any((q) => q.agent == a.id) ?? false) {
    return const ActivityView(AxIcon.comment, 'Wants to know something');
  }
  if (a.ended == Outcome.failed) {
    final words = switch (a.limit) {
      null => 'Stopped with an error',
      LimitStop(billing: true) => 'Its account cannot be billed',
      _ => 'Plan limit reached',
    };
    return ActivityView(AxIcon.warn, words, failed: true);
  }
  final last = a.last;
  if (last == null) return null;
  return ActivityView(last.rich ? AxIcon.think : ToolRow.iconOf(last.name), switch (last.kind) {
    ItemKind.tool => toolWords(last),
    ItemKind.reasoning => 'Thinking',
    ItemKind.prompt => 'Starting',
    _ => last.open ? 'Writing' : 'Replied',
  }, failed: last.outcome == Outcome.failed);
}

/// A run that failed is seen as that, whatever its agent could do next.
AgentState stateOf(AgentModel a) =>
    a.ended == Outcome.failed ? AgentState.failed : phaseOf(a.phase);

/// What its model is called.
String? modelOf(Execution x, HostStore s) {
  final id = x.model, on = x.connection;
  if (id == null) return null;
  for (final m in s.modelsOf(on ?? '') ?? const <ModelInfo>[]) {
    if (m.id == id) return modelName(id, m.name);
  }
  return modelName(id);
}

/// What the account it uses is called.
String? _accountOf(Execution x, HostStore s) {
  final name = s.connections.where((c) => c.id == x.connection).firstOrNull?.name;
  return name == null ? null : oneLine(name, 60);
}

AgentView viewOf(AgentModel a, HostStore s) {
  return AgentView(
    id: a.id,
    name: a.name,
    state: stateOf(a),
    // What chooses its model itself is named instead.
    model: oneLine(modelOf(a.execution, s) ?? s.harnessName(a.execution.harness), 60),
    harness: s.harnessName(a.execution.harness),
    service: markOf(a.execution.provider, a.execution.model, a.execution.harness),
    connection: _accountOf(a.execution, s) ?? '',
    elapsed: '',
    context: a.context,
    contextProvenance: provenanceOf(a.contextKnown),
    recent: [?_activity(a, s)],
  );
}

/// Where one is: the folder, the session, and what stands in front of it.
class Where extends StatelessWidget {
  const Where(this.session, {super.key, this.then, this.quiet = false, this.desk});
  final SessionModel session;

  /// Its name can be pressed, and written.
  final Desk? desk;
  final String? then;

  /// Beside something that is more to the point.
  final bool quiet;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, m = session;
    return ListenableBuilder(
      listenable: m,
      builder: (_, _) {
        final at = m.workspace;
        final name = m.title.isEmpty ? 'Session' : oneLine(m.title, 120);
        final last = quiet ? t.type.ui.ink(c.ink3) : t.type.uiStrong.copyWith(fontSize: 14);
        Widget between() => Padding(
          padding: const EdgeInsets.symmetric(horizontal: 7),
          child: ExcludeSemantics(child: Text('/', style: t.type.ui.ink(c.ink4))),
        );
        Widget part(String words, TextStyle style) => Flexible(
          child: Text(words, maxLines: 1, overflow: TextOverflow.ellipsis, style: style),
        );
        return Row(
          mainAxisSize: quiet ? MainAxisSize.min : MainAxisSize.max,
          children: [
            if (at != null) ...[
              Flexible(
                child: Semantics(
                  label: 'Folder $at',
                  excludeSemantics: true,
                  child: Text(
                    folderName(at),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: t.type.ui.ink(c.ink3),
                  ),
                ),
              ),
              between(),
            ],
            if (desk case final d? when d.naming == m.id && d.lists == 0)
              Flexible(
                flex: 3,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 360),
                  child: NameField(d, m.id, m.title),
                ),
              )
            else if (desk case final d?)
              Flexible(
                child: Pressable(
                  label: name,
                  hint: 'Rename',
                  onPressed: () => d.name(m.id),
                  builder: (_, s) => Text(
                    name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: s.hovered ? last.ink(c.ink1) : last,
                  ),
                ),
              )
            else
              part(name, last),
            if (then case final p?) ...[between(), part(p, last)],
          ],
        );
      },
    );
  }
}

/// What has failed, over everything else.
class _Banner extends StatelessWidget {
  const _Banner(this.words, {required this.inset, required this.well});
  final String words;

  /// Nothing has failed: it is only to be known.
  final bool well;
  final double inset;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Padding(
      padding: EdgeInsets.fromLTRB(inset, 14, AxSpace.gutter, 0),
      child: Row(
        children: [
          if (well) AxGlyph(AxIcon.folder, color: c.ink3) else const AxLamp(AgentState.failed),
          const SizedBox(width: 10),
          Expanded(
            child: Semantics(
              liveRegion: true,
              child: Text(
                words,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: t.type.label.ink(well ? c.ink2 : c.faultText),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// What stands over the display: where one is, or what has failed, and, where the window is too narrow
/// for the list beside it, the way to the list.
class _Strip extends StatelessWidget {
  const _Strip({
    required this.problem,
    required this.well,
    required this.page,
    required this.session,
    required this.desk,
    required this.inset,
    required this.needs,
    required this.list,
    required this.onList,
    required this.onAnswer,
    required this.onStart,
    required this.onAccounts,
    required this.onFind,
    this.onLeave,
  });

  /// Leaves the page that is shown, if it can be left as it is.
  final VoidCallback? onLeave;
  final String? problem;
  final bool well;

  /// The page that is shown, if it is not a session's.
  final String? page;
  final SessionModel? session;
  final Desk desk;
  final double inset;
  final List<Waits> needs;
  final Widget Function(VoidCallback close)? list;

  /// Brings back the list, where it was put away.
  final VoidCallback? onList;

  final ValueChanged<Waits> onAnswer;
  final VoidCallback onStart, onAccounts, onFind;

  Widget _where(AxTheme t) {
    final m = session;
    final strong = t.type.uiStrong.copyWith(fontSize: 14);
    // It says itself what it is.
    if (page == 'New session') return const SizedBox.shrink();
    if (page case final p? when p != 'New agent') {
      return Semantics(header: true, child: Text(p, style: strong));
    }
    if (m == null) return const SizedBox.shrink();
    return Where(m, then: page, desk: desk);
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final said = problem == null
        ? null
        : Semantics(
            liveRegion: true,
            child: Text(
              problem!,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: t.type.label.ink(well ? c.ink2 : c.faultText),
            ),
          );
    final failed = Row(
      children: [
        if (said != null) ...[
          if (well) AxGlyph(AxIcon.folder, color: c.ink3) else const AxLamp(AgentState.failed),
          const SizedBox(width: 10),
          Expanded(child: said),
        ],
      ],
    );
    final open = list;
    if (open == null) {
      return Padding(
        padding: EdgeInsets.only(
          left: onList == null ? AxSpace.gutter : inset + AxSpace.edge,
          right: AxSpace.edge,
        ),
        child: Row(
          children: [
            if (onList case final f?) ...[
              AxButton.icon(
                AxIcon.sidebar,
                label: 'Show the sidebar',
                tone: AxTone.quiet,
                onPressed: f,
              ),
              const SizedBox(width: 10),
            ],
            Expanded(child: said == null ? _where(t) : failed),
            if (onLeave case final f?)
              AxButton.icon(AxIcon.close, label: 'Cancel', tone: AxTone.quiet, onPressed: f),
          ],
        ),
      );
    }
    final asks = [
      for (final w in needs)
        if (w.open) w,
    ];
    final stopped = [
      for (final w in needs)
        if (w.need == Need.failed || w.need == Need.limit || w.need == Need.cut) w,
    ];
    final (state, count, first, ink) = asks.isNotEmpty
        ? (AgentState.asking, '${asks.length} asking', asks.first, c.attentionText)
        : (AgentState.failed, '${stopped.length} stopped', stopped.firstOrNull, c.faultText);
    return Padding(
      padding: EdgeInsets.only(left: inset + AxSpace.edge, right: AxSpace.edge),
      child: Row(
        children: [
          AxPopover(
            width: 264,
            maxHeight: MediaQuery.sizeOf(context).height - 60,
            anchor: (context, isOpen, toggle) => AxButton.icon(
              AxIcon.list,
              label: 'Sessions',
              tone: AxTone.quiet,
              engaged: isOpen,
              onPressed: toggle,
            ),
            panel: (context, close) => open(close),
          ),
          const SizedBox(width: 8),
          if (first != null)
            Flexible(
              child: Pressable(
                label: '$count, open the first',
                onPressed: () => onAnswer(first),
                builder: (context, p) => Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    AxLamp(state),
                    const SizedBox(width: 7),
                    Flexible(
                      child: Text(
                        count,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: t.type.label.ink(ink),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          const SizedBox(width: 12),
          Expanded(
            flex: 3,
            child:
                said == null && (first == null || desk.naming == session?.id && desk.naming != null)
                ? _where(t)
                : failed,
          ),
          const SizedBox(width: 8),
          AxButton.icon(AxIcon.search, label: 'Search', tone: AxTone.quiet, onPressed: onFind),
          AxButton.icon(
            AxIcon.account,
            label: 'Accounts',
            tone: AxTone.quiet,
            onPressed: onAccounts,
          ),
          if (onLeave case final f?)
            AxButton.icon(AxIcon.close, label: 'Cancel', tone: AxTone.quiet, onPressed: f)
          else
            AxButton.icon(
              AxIcon.plus,
              label: 'New session',
              tone: AxTone.quiet,
              onPressed: onStart,
            ),
        ],
      ),
    );
  }
}

class _Side extends StatelessWidget {
  const _Side({
    required this.store,
    required this.desk,
    required this.inset,
    required this.agent,
    required this.onAgent,
    required this.onAddAgent,
    required this.onStart,
    required this.onBring,
    required this.onSettings,
    required this.onAccounts,
    required this.onSchedules,
    required this.onOpen,
    required this.onAnswer,
    required this.onGoOn,
    required this.onFind,
    required this.onHide,
    required this.view,
    this.close,
  });
  final _View view;
  final VoidCallback onFind, onHide;

  /// Closes the panel it is in, where there is no room beside the display: then it is the list alone.
  final VoidCallback? close;
  final ValueChanged<Waits> onAnswer, onGoOn;
  final HostStore store;
  final Desk desk;
  final double inset;
  final String? agent;
  final ValueChanged<String> onAgent, onOpen;

  /// In this folder, if one is named.
  final ValueChanged<String?> onStart;

  /// Of this folder.
  final ValueChanged<String> onBring;
  final VoidCallback onSettings, onAddAgent, onAccounts, onSchedules;

  void _then(VoidCallback f) {
    close?.call();
    f();
  }

  /// Of what is put away, only as much as is asked for; what is open is always in sight.
  Iterable<Placed> _shown(SessionGroup g) => switch (g.part) {
    Part.pinned || Part.folder => g.sessions,
    _ when !desk.isOpen(g.part) => g.sessions.where((x) => x.id == store.current?.id),
    Part.snoozed => g.sessions,
    Part.aside => [
      for (final (i, x) in g.sessions.indexed)
        if (i < desk.shown || x.id == store.current?.id) x,
    ],
  };

  SessionView _view(SessionInfo x, Part part) {
    final (state, said) = standOf(store, x);
    final until = x.arranged.until, folder = x.workspace;
    final age = part != Part.snoozed
        ? ageOf(x.updated)
        : until == null
        ? ''
        : whenOf(DateTime.fromMillisecondsSinceEpoch(until), DateTime.now());
    return SessionView(
      id: x.id,
      title: oneLine(x.title),
      age: age,
      working: x.running,
      state: state,
      // Under its heading the time says enough; heard alone it does not.
      said: part != Part.snoozed
          ? said
          : [
              if (said.isNotEmpty) said,
              if (age.isEmpty) 'until it is woken' else 'back $age',
            ].join(', '),
      detail: part == Part.folder || folder == null || folder.isEmpty
          ? ''
          : switch (store.folderAt(folder)?.name) {
              final n? => oneLine(literal(n), 40),
              null => folderName(folder),
            },
    );
  }

  /// At most four characters; nothing where no time was said.
  static String ageOf(int ms) {
    if (ms <= 0) return '';
    final d = DateTime.now().difference(DateTime.fromMillisecondsSinceEpoch(ms));
    if (d.inMinutes < 1) return 'now';
    if (d.inHours < 1) return '${d.inMinutes}m';
    if (d.inDays < 1) return '${d.inHours}h';
    return d.inDays < 365 ? '${d.inDays}d' : '${d.inDays ~/ 365}y';
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final m = store.current;
    final info = m == null ? null : store.sessions.where((x) => x.id == m.id).firstOrNull;
    final open = m == null
        ? null
        : ListenableBuilder(
            listenable: m,
            builder: (_, _) => ListenableBuilder(
              listenable: Listenable.merge(m.agents.values),
              builder: (_, _) => SessionPanel(
                session: SessionView(
                  id: m.id,
                  title: m.title.isEmpty ? 'Session' : m.title,
                  age: '',
                  agents: [for (final a in m.agents.values) viewOf(a, store)],
                ),
                selected: view != _View.work
                    ? null
                    : m.agents.containsKey(agent)
                    ? agent
                    : m.agents.keys.firstOrNull,
                onSelect: (id) => _then(() => onAgent(id)),
                // A replay's session has nobody to work beside.
                onAddAgent: m.workspace == null ? null : () => _then(onAddAgent),
                menu: info == null ? null : SessionMore(desk, info),
                field: desk.naming == m.id ? NameField(desk, m.id, m.title) : null,
              ),
            ),
          );
    final groups = groupsOf(store), needs = needsOf(store);
    final list = <Widget>[
      for (final (label, all) in [
        (
          'Needs you',
          [
            for (final w in needs)
              if (w.need != Need.finished) w,
          ],
        ),
        (
          'Finished',
          [
            for (final w in needs)
              if (w.need == Need.finished) w,
          ],
        ),
      ])
        if (all.isNotEmpty) ...[
          Semantics(
            liveRegion: true,
            child: SideHeading(
              label,
              trailing: Padding(
                padding: const EdgeInsets.only(right: 8),
                child: Text('${all.length}', style: t.type.small.ink(c.ink3)),
              ),
            ),
          ),
          for (final w in all) _need(w),
        ],
      for (final (i, g) in groups.indexed) ...[
        switch (g.part) {
          Part.pinned || Part.folder => SideHeading(
            g.name,
            first: close != null && i == 0 && needs.isEmpty,
            spoken: g.folder == null ? null : 'Folder ${g.folder}',
            act: g.folder == null
                ? null
                : Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      FolderMenu(
                        store,
                        g.folder!,
                        name: g.name,
                        onBring: () => _then(() => onBring(g.folder!)),
                      ),
                      AxButton.icon(
                        AxIcon.plus,
                        label: 'New session in ${g.name}',
                        tone: AxTone.quiet,
                        size: 28,
                        onPressed: () => _then(() => onStart(g.folder)),
                      ),
                    ],
                  ),
          ),
          Part.snoozed || Part.aside => SideFold(
            g.name,
            count: g.sessions.length,
            open: desk.isOpen(g.part),
            onPressed: () => desk.fold(g.part),
            // What was put off is not lost.
            state: store.needs.any((w) => w.open && g.sessions.any((x) => x.id == w.session))
                ? AgentState.asking
                : null,
          ),
        },
        for (final x in _shown(g))
          if (x.id == m?.id)
            g.part == Part.pinned ? PinnedPlace(desk, x.id, child: open!) : open!
          else if (x.info case final info?)
            SessionLine(
              desk,
              info,
              _view(info, g.part),
              key: ValueKey(info.id),
              moves: g.part == Part.pinned,
              onOpen: () => _then(() => onOpen(info.id)),
            ),
        if (g.part == Part.aside && desk.isOpen(g.part) && g.sessions.length > desk.shown)
          Align(
            alignment: Alignment.centerLeft,
            child: AxButton(
              label: 'Show ${math.min(Desk.some, g.sessions.length - desk.shown)} more',
              tone: AxTone.quiet,
              onPressed: desk.more,
            ),
          ),
      ],
      if (store.older)
        Padding(
          padding: const EdgeInsets.fromLTRB(AxSpace.row, 8, AxSpace.row, 0),
          child: Text(
            'The last ${HostStore.listed}. Older ones are in the journal.',
            style: t.type.small.ink(c.ink3),
          ),
        ),
    ];
    if (close != null) {
      return Padding(
        // With what the panel has, 8 all round.
        padding: const EdgeInsets.all(2),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: list),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        MoveArea(
          child: SizedBox(
            height: 52,
            child: Padding(
              // On the line of what stands on the canvas.
              padding: EdgeInsets.only(left: inset == 0 ? 20 : inset + 20, right: 10),
              child: Row(
                children: [
                  const AxMark(size: 18),
                  const SizedBox(width: 9),
                  Expanded(
                    child: Text(
                      'Axiom',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: t.type.uiStrong.copyWith(fontSize: 14),
                    ),
                  ),
                  AxButton.icon(
                    AxIcon.sidebar,
                    label: 'Hide the sidebar',
                    shortcut: Keymap.of(context).labelOf(Command.list),
                    tone: AxTone.quiet,
                    iconFilled: true,
                    onPressed: onHide,
                  ),
                ],
              ),
            ),
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(10, 0, 10, 0),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              NavRow(
                AxIcon.plus,
                'New session',
                keys: Keymap.of(context).labelOf(Command.start),
                selected: view == _View.start,
                act: true,
                onPressed: () => onStart(null),
              ),
              const SizedBox(height: 3),
              NavRow(
                AxIcon.search,
                'Search',
                keys: Keymap.of(context).labelOf(Command.find),
                onPressed: onFind,
              ),
            ],
          ),
        ),
        Expanded(
          child: Stack(
            children: [
              ListView(padding: const EdgeInsets.fromLTRB(10, 0, 10, 20), children: list),
              Positioned(
                left: 0,
                right: 0,
                bottom: 0,
                child: Fade(up: false, height: 20, ground: c.chassis.fill),
              ),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(10, 6, 10, 8),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (desk.undone case final u?) ...[UndoLine(desk, u), const SizedBox(height: 6)],
              // Not before there is one: they are made from Settings and the search.
              if (store.schedules.isNotEmpty || view == _View.schedules) ...[
                NavRow(
                  AxIcon.clock,
                  'Schedules',
                  selected: view == _View.schedules || view == _View.schedule,
                  onPressed: onSchedules,
                ),
                const SizedBox(height: 3),
              ],
              // Built with the store; its session's agents say for themselves when they change.
              if (m == null)
                PlanKeys(store, onAccounts: onAccounts)
              else
                ListenableBuilder(
                  listenable: m,
                  builder: (_, _) => PlanKeys(
                    store,
                    onAccounts: onAccounts,
                    on: (m.agents[agent] ?? m.agents.values.firstOrNull)?.execution,
                  ),
                ),
              NavRow(
                AxIcon.list,
                'Settings',
                keys: Keymap.of(context).labelOf(Command.settings),
                selected: view == _View.settings,
                onPressed: onSettings,
              ),
              const SizedBox(height: 3),
              NavRow(
                AxIcon.account,
                'Accounts',
                keys: Keymap.of(context).labelOf(Command.accounts),
                selected: view == _View.accounts,
                onPressed: onAccounts,
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _need(Waits w) {
    final key = ValueKey((w.session, w.agent, w.request, w.question));
    NeedsRow row() => NeedsRow(
      key: key,
      agent: w.name.isEmpty ? 'An agent' : oneLine(literal(w.name), 40),
      what: switch (w.need) {
        Need.failed => 'failed',
        Need.limit => limitWords(w.resetsAt),
        Need.finished => 'has finished',
        Need.cut => 'was cut short',
        _ => oneLine(literal(w.what), 60),
      },
      state: switch (w.need) {
        Need.failed || Need.limit => AgentState.failed,
        Need.finished => AgentState.done,
        Need.cut => AgentState.paused,
        _ => AgentState.asking,
      },
      subject: oneLine(literal(w.subject), 120),
      words: w.need == Need.question,
      session: w.title.isEmpty ? 'Session' : oneLine(literal(w.title), 60),
      age: ageOf(w.at),
      onOpen: () => _then(() => onAnswer(w)),
      act: w.need == Need.cut && w.run != null
          ? AxButton(label: 'Continue', size: 26, onPressed: () => onGoOn(w))
          : null,
    );
    // When it resets passes without a word of the host's.
    return w.resetsAt == null ? row() : EachMinute(key: key, (_, _) => row());
  }
}

class _Display extends StatelessWidget {
  const _Display(
    this.store,
    this.session, {
    required this.desk,
    required this.agent,
    required this.stale,
    required this.drafts,
    required this.onAgain,
    required this.onStop,
    required this.onCheck,
    required this.onAgent,
    required this.changes,
    required this.look,
    required this.onPath,
    required this.onChanges,
    required this.open,
    required this.onClose,
    required this.panelKey,
    required this.sizes,
    required this.onSizes,
    required this.conversation,
    required this.looks,
    required this.banner,
    required this.onList,
    required this.inset,
    required this.alone,
    required this.small,
  });

  /// Whether the panel is shown, now.
  final bool Function() open;
  final VoidCallback onClose;
  final Widget Function() panelKey;
  final (double, double) sizes;
  final ValueChanged<(double, double)> onSizes;

  /// Keeps what is being read and written when the window is made wider or narrower.
  final GlobalKey conversation;

  /// How much has changed is looked at without being asked.
  final bool looks;
  final Widget? banner;
  final VoidCallback? onList;
  final double inset;

  /// The list is put away, so where one is has to be said; the window is small, and it is said above.
  final bool alone, small;
  final FolderChanges changes;
  final FolderLook look;

  /// A path in an answer was pressed: of the folder, or of the copy of the agent named.
  final void Function(String path, int? line, String? agent) onPath;

  /// What has changed is to be shown, whatever the panel shows now.
  final VoidCallback onChanges;
  final ValueChanged<String> onAgent;
  final HostStore store;
  final Desk desk;
  final Drafts drafts;
  final ValueChanged<String> onStop;

  /// Another is to look over what an agent did.
  final ValueChanged<AgentModel> onCheck;
  final SessionModel session;
  final String? agent;
  final bool stale;
  final VoidCallback onAgain;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: session,
    builder: (context, _) {
      final a = session.agents[agent] ?? session.agents.values.firstOrNull;
      if (session.fault case final f?) {
        return _bare(
          _Word('This session cannot be shown', detail: f, action: ('Try again', onAgain)),
        );
      }
      if (!session.loaded) {
        return _bare(_Word(stale ? 'Waiting for the host' : 'Reading the session'));
      }
      if (a == null) return _bare(const _Word('No agent has worked here yet'));
      return _work(context, a);
    },
  );

  /// With nothing to show: the way back to the list stays.
  Widget _bare(Widget word) {
    final all = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ?banner,
        if (!small)
          MoveArea(
            child: SizedBox(
              height: 44,
              child: Padding(
                padding: EdgeInsets.only(left: inset, right: AxSpace.edge, bottom: 8),
                child: Row(
                  children: [
                    if (onList case final f?) ...[
                      AxButton.icon(
                        AxIcon.sidebar,
                        label: 'Show the sidebar',
                        tone: AxTone.quiet,
                        onPressed: f,
                      ),
                      const SizedBox(width: 12),
                    ],
                    Expanded(child: Where(session, desk: desk)),
                  ],
                ),
              ),
            ),
          ),
        Expanded(child: word),
      ],
    );
    return small ? all : AxCanvas(child: all);
  }

  /// Somebody looks: the window has their attention.
  static bool get _attended => switch (WidgetsBinding.instance.lifecycleState) {
    null || AppLifecycleState.resumed => true,
    _ => false,
  };

  Widget _work(BuildContext context, AgentModel a) {
    final c = Ax.of(context).colors;
    final acts = a.access != null;
    if (_attended &&
        store.needs.any((w) => w.session == session.id && w.agent == a.id && !w.open)) {
      WidgetsBinding.instance.addPostFrameCallback((_) => store.seen(session.id, a.id));
    }
    if (looks && acts && !a.apart) {
      WidgetsBinding.instance.addPostFrameCallback((_) => unawaited(changes.lookOnce()));
    }
    final talk = KeyedSubtree(
      key: conversation,
      child: LayoutBuilder(
        builder: (context, box) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Expanded(
              child: ListenableBuilder(
                listenable: a,
                builder: (context, full) => a.last != null || a.ended != null || a.waits.isNotEmpty
                    ? full!
                    : Padding(
                        padding: EdgeInsets.fromLTRB(
                          AxSpace.beside(box.maxWidth),
                          20,
                          AxSpace.gutter,
                          0,
                        ),
                        child: Text('No messages yet.', style: Ax.of(context).type.ui.ink(c.ink3)),
                      ),
                child: CommandArea(
                  1,
                  child: LinkArea(
                    store,
                    session.id,
                    root: session.workspace,
                    names: {for (final x in session.agents.values) x.id: oneLine(x.name, 40)},
                    onPath: session.workspace == null
                        ? null
                        : (path, line) => onPath(path, line, a.apart ? a.id : null),
                    onBrowser: Browsers.made
                        ? (agent) {
                            onChanges();
                            look.showBrowser(agent);
                          }
                        : null,
                    child: AttachedScope(
                      read: store.attached,
                      child: FindHere(
                        a,
                        builder: (view) => TranscriptView(
                          a,
                          key: view,
                          takes: true,
                          onQuote: acts && !a.loop
                              ? (q) => drafts.of(session.id, a.id).add(q)
                              : null,
                          after: acts ? GoesOn(store, session.id, a, live: !stale) : null,
                          foot: acts && !a.loop
                              ? WaitingRows(
                                  store,
                                  session.id,
                                  a,
                                  draft: drafts.of(session.id, a.id),
                                  live: !stale,
                                  key: ValueKey(('waits', session.id, a.id)),
                                )
                              : null,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
            // In a window too small for all of it, its end is in sight and the rest scrolls.
            ConstrainedBox(
              constraints: BoxConstraints(maxHeight: box.maxHeight),
              child: SingleChildScrollView(
                reverse: true,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (session.requests.values.any(
                      (r) => !acts || r.opened.answerable != Answerable.live,
                    ))
                      _Asked(session, all: !acts),
                    if (acts)
                      ListenableBuilder(
                        listenable: a,
                        builder: (context, _) => CommandArea(
                          2,
                          child: Talk(
                            store,
                            session,
                            a,
                            draft: drafts.of(session.id, a.id),
                            drafts: drafts,
                            changed: a.apart
                                ? null
                                : () => [
                                    for (final f in changes.all?.files ?? const <Changed>[])
                                      if (f.what != 'removed')
                                        [
                                          ?changes.repository,
                                          f.path,
                                        ].where((p) => p.isNotEmpty).join('/'),
                                  ],
                            onReview: (r) {
                              if (r.reads) {
                                onPath(r.path, r.lines.firstOrNull?.number, a.apart ? a.id : null);
                              } else {
                                onChanges();
                              }
                              drafts.of(session.id, a.id).remarks.review(r);
                            },
                            live: !stale,
                            onAgent: onAgent,
                            onStop: switch (a.run) {
                              final run?
                                  when !stale &&
                                      (a.phase == AgentPhase.running ||
                                          a.phase == AgentPhase.asking) =>
                                () => onStop(run),
                              _ => null,
                            },
                            // What is asked stays in sight beside its keys.
                            room: box.maxHeight * .35,
                            key: ValueKey('${session.id} ${a.id}'),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
    final all = ListenableBuilder(
      listenable: Listenable.merge([changes, a, look]),
      child: talk,
      builder: (context, talk) {
        final names = {for (final x in session.agents.values) x.id: x.name};
        final lead = [
          if (a.plans) AgentPlan(a, key: ValueKey((a.id, 'plan'))),
          if (look.finding) FileFinder(look, key: ValueKey((session.id, 'find'))),
          JobsPart(
            store,
            session.id,
            names: names,
            onBrowse: Browsers.made ? look.showBrowser : null,
            key: ValueKey((session.id, 'jobs')),
          ),
          if (Terminals.made)
            TerminalsPart(
              store,
              session.id,
              commands: store.folderAt(session.workspace ?? '')?.commands ?? const [],
              onOpen: look.showTerminal,
              key: ValueKey((session.id, 'terminals')),
            ),
        ];
        final tail = [
          FileTree(look, key: ValueKey((session.id, a.apart ? a.id : '', 'tree'))),
          AllowedPart(store, session, key: ValueKey((session.id, 'allowed'))),
        ];
        final reading =
            look.reads || look.searching || look.terminal != null || look.browser != null;
        final panel = !open()
            ? null
            : CallbackShortcuts(
                bindings: {
                  // Escape is a terminal's own.
                  if (look.terminal == null)
                    const SingleActivator(LogicalKeyboardKey.escape): reading
                        ? () => look.reads
                              ? look.close()
                              : look.browser != null
                              ? look.showBrowser(null)
                              : look.search(false)
                        : onClose,
                },
                child: CommandArea(
                  3,
                  child: FocusTraversalGroup(
                    child: look.browser != null
                        ? AgentPage(
                            store,
                            session.id,
                            look.browser!,
                            name: names[look.browser!],
                            draft: drafts.of(session.id, a.id),
                            onClose: () => look.showBrowser(null),
                            key: ValueKey((session.id, 'page', look.browser)),
                          )
                        : look.terminal != null
                        ? TerminalView(
                            store,
                            look.terminal!,
                            draft: drafts.of(session.id, a.id),
                            onClose: () => look.showTerminal(null),
                            onShow: look.showTerminal,
                            onPath: (p, l) => onPath(p, l, null),
                            key: ValueKey((session.id, look.terminal)),
                          )
                        : look.reads
                        ? FileReader(
                            look,
                            draft: drafts.of(session.id, a.id),
                            key: ValueKey((session.id, 'read')),
                          )
                        : look.searching
                        ? FileSearch(look, key: ValueKey((session.id, 'search')))
                        : a.apart
                        ? CopyView(
                            store,
                            session,
                            a,
                            draft: drafts.of(session.id, a.id),
                            lead: lead,
                            tail: tail,
                            onRead: (p) => onPath(p, null, a.id),
                            onCheck: stale ? null : () => onCheck(a),
                            onAgent: onAgent,
                            key: ValueKey((session.id, a.id)),
                          )
                        : ChangesView(
                            changes,
                            agent: a.name,
                            draft: drafts.of(session.id, a.id),
                            lead: lead,
                            tail: tail,
                            onRead: (p) => onPath(p, null, null),
                            of: a.id,
                            onCheck: stale || a.loop ? null : () => onCheck(a),
                            onAgent: onAgent,
                            key: ValueKey(session.id),
                          ),
                  ),
                ),
              );
        return Beside(
          main: talk!,
          panel: panel,
          // What is in a copy is read before it is applied.
          wide: a.apart || changes.reads || reading,
          sizes: sizes,
          onSizes: onSizes,
        );
      },
    );
    final work = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (!small) ?banner,
        // The transcript between these two looks after itself.
        ListenableBuilder(
          listenable: Listenable.merge([a, changes]),
          builder: (context, _) => MoveArea(child: _bar(context, a)),
        ),
        Expanded(child: all),
      ],
    );
    return small ? work : AxCanvas(child: work);
  }

  Widget _bar(BuildContext context, AgentModel a) {
    final t = Ax.of(context), c = t.colors;
    final x = a.execution;
    final acts = a.access != null;
    return AgentBar(
      name: a.name,
      state: stateOf(a),
      mark: markOf(x.provider, x.model, x.harness),
      inset: small ? AxSpace.gutter : inset,
      height: small ? 40 : 44,
      said: !acts,
      lead: onList == null
          ? null
          : Padding(
              padding: const EdgeInsets.only(right: 12),
              child: AxButton.icon(
                AxIcon.sidebar,
                label: 'Show the sidebar',
                tone: AxTone.quiet,
                onPressed: onList,
              ),
            ),
      where: alone ? Where(session, quiet: true, desk: desk) : null,
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          // What it runs on is not chosen beside its words: it is said here.
          if (!acts || a.loop)
            Flexible(
              child: Text(
                [
                  for (final p in [
                    modelOf(x, store),
                    store.harnessName(x.harness),
                    _accountOf(x, store),
                  ])
                    if (p != null) oneLine(p, 60),
                ].join('   '),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: t.type.label.ink(c.ink3),
              ),
            ),
          if (!acts && (a.context ?? a.contextUsed) != null) ...[
            const SizedBox(width: 10),
            Flexible(
              child: ContextGauge(
                ContextView(
                  share: a.context,
                  used: a.contextUsed,
                  window: a.contextWindow,
                  provenance: provenanceOf(a.contextKnown),
                ),
              ),
            ),
          ],
          if (stale) ...[
            const SizedBox(width: 10),
            Flexible(
              child: Text(
                'not live',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: t.type.label.ink(c.attentionText),
              ),
            ),
          ],
          if (acts) ...[const SizedBox(width: 6), panelKey()],
        ],
      ),
    );
  }
}

/// What an agent says that it means to do.
class AgentPlan extends StatefulWidget {
  const AgentPlan(this.agent, {super.key});
  final AgentModel agent;
  @override
  State<AgentPlan> createState() => _AgentPlanState();
}

class _AgentPlanState extends State<AgentPlan> {
  bool _folded = false;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, a = widget.agent;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (a.steps.isEmpty)
          PanelHeading(
            'Plan',
            null,
            folded: _folded,
            onFold: () => setState(() => _folded = !_folded),
          )
        else
          PlanView(
            [
              for (final s in a.steps)
                TaskView(oneLine(literal(s.text), 200), switch (s.state) {
                  TodoState.done => TaskState.done,
                  // A run that has ended does nothing any more, whatever it said last.
                  TodoState.doing when a.run != null => TaskState.active,
                  _ => TaskState.todo,
                }),
            ],
            folded: _folded,
            onFold: () => setState(() => _folded = !_folded),
          ),
        if (a.stepsText case final words? when !_folded)
          Padding(
            padding: const EdgeInsets.fromLTRB(AxSpace.card, 0, AxSpace.card, 10),
            child: Text(visible(cutTo(words, 4000)), style: t.type.ui.ink(c.ink2)),
          ),
      ],
    );
  }
}

/// What agents of the session have asked and nobody can answer here: it is history, or a replay's.
class _Asked extends StatelessWidget {
  const _Asked(this.session, {required this.all});
  final SessionModel session;
  final bool all;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return ConstrainedBox(
      constraints: const BoxConstraints(maxHeight: 180),
      child: LayoutBuilder(
        builder: (context, box) => SingleChildScrollView(
          padding: EdgeInsets.fromLTRB(
            AxSpace.beside(box.maxWidth),
            10,
            AxSpace.beside(box.maxWidth),
            12,
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final r in session.requests.values)
                if (all || r.opened.answerable != Answerable.live)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 6),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          '${session.agents[r.opened.agent]?.name ?? 'An agent'} ${literal(r.opened.what)}'
                          '${r.opened.answerable == Answerable.no ? ' (no longer waiting)' : ''}',
                          style: t.type.label.ink(c.attentionText),
                        ),
                        Text(literal(r.opened.subject), style: t.type.code.ink(c.ink1)),
                        Text(literal(r.opened.scope), style: t.type.label.ink(c.ink3)),
                      ],
                    ),
                  ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Word extends StatelessWidget {
  const _Word(this.text, {this.detail, this.action});
  final String text;
  final String? detail;
  final (String, VoidCallback)? action;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Center(
      child: SingleChildScrollView(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 380),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(text, textAlign: TextAlign.center, style: t.type.title.ink(c.ink2)),
              if (detail case final d?) ...[
                const SizedBox(height: 8),
                Text(visible(d), textAlign: TextAlign.center, style: t.type.ui.ink(c.ink3)),
              ],
              if (action case (final l, final f)?) ...[
                const SizedBox(height: 14),
                AxButton(label: l, onPressed: f),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
