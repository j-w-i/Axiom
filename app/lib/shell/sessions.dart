import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/arranged.dart';
import '../host/host_store.dart';
import '../host/proto.dart';
import '../patterns/models.dart';
import '../patterns/session_panel.dart';
import '../transcript/safe_text.dart';
import '../ui/commands.dart';
import '../ui/keymap.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/overlay.dart';
import '../ui/status.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'start.dart';

/// What a folder is called: the last part of its path.
String folderName(String path) => oneLine(
  literal(path.split(RegExp(r'[/\\]')).lastWhere((x) => x.isNotEmpty, orElse: () => path)),
  80,
);

/// What the sessions of a group have in common.
enum Part { pinned, folder, snoozed, aside }

/// A session in its place in the list. One that is open and that the host has not listed yet has no
/// [info].
typedef Placed = ({String id, SessionInfo? info});
typedef SessionGroup = ({Part part, String name, String? folder, List<Placed> sessions});

/// The sessions as the list has them. Those that are pinned stand first, in the order their person
/// has put them in. The rest are by folder, in the order they were made in: one stays where it is when
/// it is opened, and when it works. What is out of the way is at the end.
List<SessionGroup> groupsOf(HostStore store) {
  final m = store.current;
  const unlisted = 1 << 62;
  final pins = <SessionInfo>[], later = <SessionInfo>[], aside = <SessionInfo>[];
  final all = <(String?, int, Placed)>[];
  for (final x in store.sessions) {
    final a = x.arranged;
    if (a.aside != null) {
      aside.add(x);
    } else if (a.snoozed) {
      later.add(x);
    } else if (a.pinned) {
      pins.add(x);
    } else {
      all.add((x.workspace, x.created, (id: x.id, info: x)));
    }
  }
  if (m != null && !store.sessions.any((x) => x.id == m.id)) {
    all.add((m.workspace, unlisted, (id: m.id, info: null)));
  }
  mergeSort(all, compare: (a, b) => b.$2.compareTo(a.$2));
  int by(int a, String x, String y) => a != 0 ? a : x.compareTo(y);
  pins.sort((a, b) => by(a.arranged.place.compareTo(b.arranged.place), a.id, b.id));
  // What is back first is first; what has to be woken, last.
  later.sort(
    (a, b) =>
        by((a.arranged.until ?? unlisted).compareTo(b.arranged.until ?? unlisted), a.id, b.id),
  );
  aside.sort((a, b) => by(b.arranged.aside!.compareTo(a.arranged.aside!), a.id, b.id));

  final folders = <String?, List<Placed>>{};
  for (final (folder, _, x) in all) {
    (folders[folder == null || folder.isEmpty ? null : folder] ??= []).add(x);
  }
  final names = <String, int>{};
  for (final f in folders.keys.nonNulls) {
    names.update(folderName(f), (n) => n + 1, ifAbsent: () => 1);
  }
  // Two folders of one name are told apart by where they are.
  String called(String f) {
    final name = folderName(f);
    if (names[name] == 1) return name;
    final parts = f.split(RegExp(r'[/\\]')).where((x) => x.isNotEmpty).toList();
    return parts.length < 2
        ? name
        : oneLine(literal(parts.sublist(parts.length - 2).join('/')), 80);
  }

  final groups = <SessionGroup>[
    for (final MapEntry(key: f, value: v) in folders.entries)
      (
        part: Part.folder,
        name: f == null
            ? (folders.length == 1 ? 'Sessions' : 'No folder')
            : switch (store.folderAt(f)?.name) {
                final n? => oneLine(literal(n), 80),
                null => called(f),
              },
        folder: f,
        sessions: v,
      ),
  ];
  // Pinned folders first, in the order they would have stood in.
  bool pinned(String? f) => f != null && (store.folderAt(f)?.pinned ?? false);
  SessionGroup of(Part part, String name, List<SessionInfo> all) =>
      (part: part, name: name, folder: null, sessions: [for (final x in all) (id: x.id, info: x)]);
  return [
    if (pins.isNotEmpty) of(Part.pinned, 'Pinned', pins),
    ...groups.where((g) => pinned(g.folder)),
    ...groups.where((g) => !pinned(g.folder)),
    if (later.isNotEmpty) of(Part.snoozed, 'Snoozed', later),
    if (aside.isNotEmpty) of(Part.aside, 'Set aside', aside),
  ];
}

/// The sessions as the list has them, from the top, without those that are out of the way.
List<String> sessionOrder(HostStore store) => [
  for (final g in groupsOf(store))
    if (g.part == Part.pinned || g.part == Part.folder)
      for (final x in g.sessions) x.id,
];

/// What is to be shown of what waits for a person: not of a session they have put off, or away.
List<Waits> needsOf(HostStore store) {
  final aside = {
    for (final x in store.sessions)
      if (x.arranged.aside != null) x.id,
  };
  return [
    for (final w in store.needs)
      if (!w.snoozed && !aside.contains(w.session)) w,
  ];
}

/// How a session stands that is not open, and in words: what asks goes before what went wrong, that
/// before what works, and what has ended last.
(AgentState?, String) standOf(HostStore store, SessionInfo x) {
  if (store.faults.containsKey(x.id)) return (AgentState.failed, 'cannot be read or written');
  Need? worst;
  const order = [Need.asks, Need.failed, Need.limit, Need.finished];
  for (final w in store.needs) {
    if (w.session != x.id || !order.contains(w.need)) continue;
    if (worst == null || order.indexOf(w.need) < order.indexOf(worst)) worst = w.need;
  }
  return switch (worst) {
    Need.asks => (AgentState.asking, 'asks'),
    Need.failed => (AgentState.failed, 'failed'),
    Need.limit => (AgentState.failed, 'has reached a limit'),
    _ when x.running => (AgentState.running, 'at work'),
    Need.finished => (AgentState.done, 'finished, not seen'),
    _ => (null, ''),
  };
}

String _clock(DateTime t) => '${t.hour}:${'${t.minute}'.padLeft(2, '0')}';
const _days = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
const _months = [
  'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', //
  'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec',
];

/// A time to come, as short as it can be said; [whole]: with its hour also when it is far off.
String whenOf(DateTime t, DateTime now, {bool whole = false}) {
  final day = DateTime(t.year, t.month, t.day), today = DateTime(now.year, now.month, now.day);
  if (day == today) return _clock(t);
  if (t.isBefore(DateTime(now.year, now.month, now.day + 7))) {
    return '${_days[t.weekday - 1]} ${_clock(t)}';
  }
  final year = t.year == now.year ? '' : ' ${t.year}';
  return '${t.day} ${_months[t.month - 1]}$year${whole ? ' ${_clock(t)}' : ''}';
}

/// What was done, and how it was before.
class Undone {
  Undone(this.kind, this.words, this.before);

  /// Of one kind, one after the other, they are undone together.
  final String kind;
  String words;
  final List<Before> before;
}

/// What a person does with their sessions: one for the window, whichever list shows them.
class Desk extends ChangeNotifier {
  Desk(this.store, {required this.say});
  final HostStore store;

  /// Says what did not come about.
  final ValueChanged<String?> say;

  @visibleForTesting
  static DateTime Function() now = DateTime.now;

  /// How long what was done can be undone with one press.
  static const lasts = Duration(seconds: 8);

  /// How many of those set aside are shown at first, and with each press more.
  static const some = 20;

  final _open = <Part>{};
  bool isOpen(Part p) => _open.contains(p);
  void fold(Part p) {
    _open.remove(p) || _open.add(p);
    shown = some;
    notifyListeners();
  }

  int shown = some;
  void more() {
    shown += some;
    notifyListeners();
  }

  /// The session that is being named.
  String? naming;

  /// The one whose row has the keyboard.
  static String? get at => FocusManager.instance.primaryFocus?.context
      ?.findAncestorWidgetOfExactType<SessionLine>()
      ?.session
      .id;

  void name(String? id) {
    if (naming == id) return;
    naming = id;
    notifyListeners();
  }

  /// The session of which it is asked whether it is to be deleted.
  SessionInfo? deleting;
  void delete(SessionInfo? x) {
    if (deleting?.id == x?.id) return;
    deleting = x;
    notifyListeners();
  }

  /// How many lists are open in which its name is written, before it is where one is.
  int lists = 0;

  /// One after the other: a second press goes by what the first has made of the list.
  Future<void> _turn = Future.value();
  Future<void> _then(Future<void> Function() f) => _turn = _turn.then((_) => _gone ? null : f());

  Undone? undone;
  Timer? _until;
  bool _held = false, _gone = false;

  /// While the hand or the keyboard is on it, it stays.
  void hold(bool v) {
    _held = v;
    _again();
  }

  void _again() {
    _until?.cancel();
    if (undone != null && !_held) _until = Timer(lasts, _forget);
  }

  void _forget() {
    _until?.cancel();
    undone = null;
    _held = false;
    if (!_gone) notifyListeners();
  }

  /// [words] for one session, and [many] for more, after their number.
  Future<void> _do(
    List<String> ids,
    Json act, {
    required String kind,
    required String words,
    required String many,
    required String not,
  }) => _then(() => _does(ids, act, kind: kind, words: words, many: many, not: not));

  Future<void> _does(
    List<String> ids,
    Json act, {
    required String kind,
    required String words,
    required String many,
    required String not,
  }) async {
    say(null);
    final List<Before> before;
    try {
      before = await store.arrange(ids, act);
    } on Object catch (e) {
      return say('$not: ${wordsOf(e)}');
    }
    if (_gone) return;
    final was = undone;
    final all = <String, Before>{
      if (was != null && was.kind == kind)
        for (final b in was.before) b.session: b,
    };
    for (final b in before) {
      all[b.session] = all[b.session]?.then(b) ?? b;
    }
    // More than the host takes back at once is no slip of the hand.
    final kept = all.values.toList();
    undone = Undone(
      kind,
      kept.length == 1 ? words : '${kept.length} $many',
      kept.length <= 100 ? kept : kept.sublist(kept.length - 100),
    );
    _again();
    notifyListeners();
  }

  Future<void> undo() => _then(_undo);
  Future<void> _undo() async {
    final u = undone;
    if (u == null) return;
    _forget();
    try {
      await store.arrange(const [], Arrange.restore(u.before));
    } on Object catch (e) {
      say('Not undone: ${wordsOf(e)}');
    }
  }

  Future<void> aside(String id) => _do(
    [id],
    Arrange.aside,
    kind: 'aside',
    words: 'Set aside',
    many: 'set aside',
    not: 'Not set aside',
  );
  Future<void> back(String id) => _do(
    [id],
    Arrange.back,
    kind: 'back',
    words: 'Back in the list',
    many: 'back in the list',
    not: 'Not brought back',
  );
  Future<void> wake(String id) =>
      _do([id], Arrange.wake, kind: 'wake', words: 'Woken', many: 'woken', not: 'Not woken');
  Future<void> snooze(String id, DateTime? until) => _do(
    [id],
    Arrange.snooze(until?.millisecondsSinceEpoch),
    kind: 'snooze',
    words: until == null ? 'Snoozed' : 'Snoozed until ${whenOf(until, now(), whole: true)}',
    many: 'snoozed',
    not: 'Not snoozed',
  );
  Future<void> pin(String id, {required bool on}) => _do(
    [id],
    on ? Arrange.pin : Arrange.unpin,
    kind: on ? 'pin' : 'unpin',
    words: on ? 'Pinned' : 'Unpinned',
    many: on ? 'pinned' : 'unpinned',
    not: on ? 'Not pinned' : 'Not unpinned',
  );

  /// The pinned that are in the list, in order.
  List<String> get pinned => [
    for (final g in groupsOf(store))
      if (g.part == Part.pinned)
        for (final x in g.sessions) x.id,
  ];

  /// Up or down among the pinned; at an end it stays.
  Future<void> move(String id, int by) => _then(() async {
    final all = pinned, i = all.indexOf(id);
    if (i < 0 || i + by < 0 || i + by >= all.length) return;
    await _put(all, id, i + by);
  });

  /// Where [onto] stands, which makes room.
  Future<void> drop(String id, String onto) => _then(() async {
    final all = pinned, to = all.indexOf(onto);
    if (id == onto || to < 0 || !all.contains(id)) return;
    await _put(all, id, to);
  });

  Future<void> _put(List<String> all, String id, int to) {
    final others = [
      for (final x in all)
        if (x != id) x,
    ];
    return _does(
      [id],
      Arrange.place(to == 0 ? null : others[to - 1]),
      kind: 'move',
      words: 'Moved to ${to + 1} of ${all.length}',
      many: 'moved',
      not: 'Not moved',
    );
  }

  /// With no words, it has its first name again.
  Future<void> rename(String id, String title) async {
    say(null);
    try {
      await store.rename(id, title);
    } on Object catch (e) {
      say('Not renamed: ${wordsOf(e)}');
    }
  }

  Future<void> unseen(String id) async {
    say(null);
    try {
      await store.unseen(id);
    } on Object catch (e) {
      say('Not marked: ${wordsOf(e)}');
    }
  }

  @override
  void dispose() {
    _gone = true;
    _until?.cancel();
    super.dispose();
  }
}

/// A list over the page: while it is there, the open session's name is written in it alone.
class ListOver extends StatefulWidget {
  const ListOver(this.desk, {required this.child, super.key});
  final Desk desk;
  final Widget child;
  @override
  State<ListOver> createState() => _ListOverState();
}

class _ListOverState extends State<ListOver> {
  late final Desk _desk = widget.desk;
  @override
  void initState() {
    super.initState();
    _desk.lists++;
  }

  @override
  void dispose() {
    _desk.lists--;
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// Where a session's name is written, in its place. Enter keeps it, and so does going elsewhere;
/// Escape leaves it as it was.
class NameField extends StatefulWidget {
  const NameField(this.desk, this.id, this.title, {super.key});
  final Desk desk;
  final String id, title;
  @override
  State<NameField> createState() => _NameFieldState();
}

class _NameFieldState extends State<NameField> {
  late final _words = TextEditingController(text: widget.title)
    ..selection = TextSelection(baseOffset: 0, extentOffset: widget.title.length);
  final _focus = FocusNode();
  final _back = FocusManager.instance.primaryFocus;
  bool _had = false, _done = false;

  @override
  void initState() {
    super.initState();
    _focus.addListener(() {
      if (_focus.hasFocus) {
        _had = true;
      } else if (_had &&
          // A window that is left keeps what is being written.
          (WidgetsBinding.instance.lifecycleState ?? AppLifecycleState.resumed) ==
              AppLifecycleState.resumed) {
        _leave(keep: true);
      }
    });
  }

  void _leave({required bool keep, bool back = false}) {
    if (_done) return;
    _done = true;
    final said = _words.text.trim();
    if (keep && said != widget.title.trim()) unawaited(widget.desk.rename(widget.id, said));
    if (widget.desk.naming == widget.id) widget.desk.name(null);
    if (back && _back?.context != null) _back!.requestFocus();
  }

  @override
  void dispose() {
    _words.dispose();
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(LogicalKeyboardKey.escape): () => _leave(keep: false, back: true),
    },
    child: TapRegion(
      onTapOutside: (_) => _leave(keep: true),
      child: AxField(
        label: 'Name of the session',
        placeholder: 'Its first name',
        controller: _words,
        focusNode: _focus,
        autofocus: true,
        onSubmitted: (_) => _leave(keep: true, back: true),
      ),
    ),
  );
}

enum _Do {
  rename,
  pin,
  unpin,
  up,
  down,
  snooze,
  wake,
  aside,
  back,
  unseen,
  soon,
  tomorrow,
  monday,
  woken,
  delete,
}

/// What can be done with one session.
class SessionMenu extends StatefulWidget {
  const SessionMenu(this.desk, this.session, {required this.close, super.key});
  final Desk desk;
  final SessionInfo session;
  final VoidCallback close;
  @override
  State<SessionMenu> createState() => _SessionMenuState();
}

class _SessionMenuState extends State<SessionMenu> {
  bool _snoozing = false;

  @override
  Widget build(BuildContext context) {
    final d = widget.desk, x = widget.session, a = x.arranged, now = Desk.now();
    final soon = now.add(const Duration(hours: 3));
    final tomorrow = DateTime(now.year, now.month, now.day + 1, 9);
    final monday = DateTime(now.year, now.month, now.day + 8 - now.weekday, 9);
    final pinned = d.pinned, at = pinned.indexOf(x.id);
    final asks = d.store.needs.any((w) => w.session == x.id && w.need == Need.asks);
    final waits = d.store.needs.any((w) => w.session == x.id);
    return AxMenu<_Do>(
      // Another menu, that takes the keyboard anew.
      key: ValueKey(_snoozing),
      label: _snoozing ? 'Snooze ${oneLine(x.title, 60)}' : 'More for ${oneLine(x.title, 60)}',
      items: _snoozing
          ? [
              AxMenuItem(_Do.soon, 'In 3 hours', detail: whenOf(soon, now)),
              AxMenuItem(_Do.tomorrow, 'Tomorrow', detail: whenOf(tomorrow, now)),
              if (monday != tomorrow)
                AxMenuItem(_Do.monday, 'Next Monday', detail: whenOf(monday, now, whole: true)),
              const AxMenuItem(_Do.woken, 'Until I wake it'),
            ]
          : [
              if (a.aside != null)
                AxMenuItem(
                  _Do.back,
                  'Back to the list',
                  // What put it there, if that was no person.
                  detail: a.why == null ? null : oneLine(literal(a.why!), 40),
                ),
              if (a.snoozed) const AxMenuItem(_Do.wake, 'Wake now'),
              AxMenuItem(_Do.rename, 'Rename…', detail: Keymap.of(context).labelOf(Command.rename)),
              if (!a.away) ...[
                a.pinned
                    ? const AxMenuItem(_Do.unpin, 'Unpin')
                    : const AxMenuItem(_Do.pin, 'Pin to the top'),
                if (at > 0) const AxMenuItem(_Do.up, 'Move up', detail: 'Alt+Up'),
                if (at >= 0 && at < pinned.length - 1)
                  const AxMenuItem(_Do.down, 'Move down', detail: 'Alt+Down'),
              ],
              if (!x.running && !waits && a.aside == null)
                const AxMenuItem(_Do.unseen, 'Mark as not seen'),
              if (a.aside == null) ...[
                AxMenuItem(_Do.snooze, a.snoozed ? 'Another time…' : 'Snooze…'),
                AxMenuItem(
                  _Do.aside,
                  'Set aside',
                  enabled: !asks && !x.running,
                  why: asks ? 'It asks something' : 'It is at work',
                ),
              ],
              const AxMenuItem(_Do.delete, 'Delete…', ruled: true),
            ],
      onChosen: (v) {
        if (v == _Do.snooze) return setState(() => _snoozing = true);
        widget.close();
        final id = x.id;
        switch (v) {
          case _Do.rename:
            d.name(id);
          case _Do.pin || _Do.unpin:
            unawaited(d.pin(id, on: v == _Do.pin));
          case _Do.up || _Do.down:
            unawaited(d.move(id, v == _Do.up ? -1 : 1));
          case _Do.wake:
            unawaited(d.wake(id));
          case _Do.aside:
            unawaited(d.aside(id));
          case _Do.back:
            unawaited(d.back(id));
          case _Do.unseen:
            unawaited(d.unseen(id));
          case _Do.soon:
            unawaited(d.snooze(id, soon));
          case _Do.tomorrow:
            unawaited(d.snooze(id, tomorrow));
          case _Do.monday:
            unawaited(d.snooze(id, monday));
          case _Do.woken:
            unawaited(d.snooze(id, null));
          case _Do.delete:
            d.delete(x);
          case _Do.snooze:
        }
      },
    );
  }
}

/// The key of the open session's menu.
class SessionMore extends StatelessWidget {
  const SessionMore(this.desk, this.session, {super.key});
  final Desk desk;
  final SessionInfo session;
  @override
  Widget build(BuildContext context) => AxPopover(
    width: 244,
    anchor: (context, open, toggle) => AxButton.icon(
      AxIcon.more,
      label: 'More for ${oneLine(session.title, 60)}',
      tone: AxTone.quiet,
      engaged: open,
      size: 28,
      onPressed: toggle,
    ),
    panel: (context, close) => SessionMenu(desk, session, close: close),
  );
}

/// A session that is not open, and what can be done with it: by the key that is there under the hand,
/// by a secondary press, and by the keys of the keyboard.
class SessionLine extends StatefulWidget {
  const SessionLine(
    this.desk,
    this.session,
    this.view, {
    required this.onOpen,
    super.key,
    this.moves = false,
  });
  final Desk desk;
  final SessionInfo session;
  final SessionView view;
  final VoidCallback onOpen;

  /// It is among others that its person puts in order.
  final bool moves;
  @override
  State<SessionLine> createState() => _SessionLineState();
}

class _SessionLineState extends State<SessionLine> {
  final _menu = GlobalKey<AxPopoverState>();

  KeyEventResult _key(FocusNode _, KeyEvent e) {
    if (e is! KeyDownEvent) return KeyEventResult.ignored;
    final k = HardwareKeyboard.instance;
    final bare = !k.isControlPressed && !k.isMetaPressed;
    switch (e.logicalKey) {
      case LogicalKeyboardKey.contextMenu when bare:
      case LogicalKeyboardKey.f10 when bare && k.isShiftPressed && !k.isAltPressed:
        _menu.currentState?.open();
      case LogicalKeyboardKey.arrowUp when bare && k.isAltPressed && widget.moves:
        unawaited(widget.desk.move(widget.session.id, -1));
      case LogicalKeyboardKey.arrowDown when bare && k.isAltPressed && widget.moves:
        unawaited(widget.desk.move(widget.session.id, 1));
      case _:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final d = widget.desk, x = widget.session, id = x.id;
    if (d.naming == id) return NameField(d, id, oneLine(x.title, 500));
    final row = Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: _key,
      child: AxPopover(
        key: _menu,
        alignEnd: true,
        anchor: (context, open, toggle) => SessionRow(
          widget.view,
          onOpen: () {
            if (open) toggle();
            widget.onOpen();
          },
          held: open,
          onMenu: toggle,
          actions: {
            const CustomSemanticsAction(label: 'More'): toggle,
            const CustomSemanticsAction(label: 'Rename'): () => d.name(id),
          },
          menu: AxButton.icon(
            AxIcon.more,
            label: 'More for ${widget.view.title}',
            tone: AxTone.quiet,
            engaged: open,
            size: 26,
            onPressed: toggle,
          ),
        ),
        panel: (context, close) => SessionMenu(d, x, close: close),
      ),
    );
    if (!widget.moves) return row;
    final t = Ax.of(context);
    return LayoutBuilder(
      builder: (context, box) => Draggable<String>(
        data: id,
        // Over everything, where nothing of the list is above it.
        feedback: Ax(
          theme: t,
          child: Directionality(
            textDirection: TextDirection.ltr,
            child: SizedBox(
              width: box.maxWidth,
              child: Surface(
                t.colors.overlay,
                radius: AxRadius.key,
                child: SessionRow(widget.view, onOpen: () {}),
              ),
            ),
          ),
        ),
        childWhenDragging: Opacity(opacity: .4, child: row),
        child: PinnedPlace(d, id, child: row),
      ),
    );
  }
}

/// A place among the pinned that another can be put in.
class PinnedPlace extends StatelessWidget {
  const PinnedPlace(this.desk, this.id, {required this.child, super.key});
  final Desk desk;
  final String id;
  final Widget child;
  @override
  Widget build(BuildContext context) => DragTarget<String>(
    onWillAcceptWithDetails: (d) => d.data != id && desk.pinned.contains(d.data),
    onAcceptWithDetails: (d) => unawaited(desk.drop(d.data, id)),
    builder: (context, over, _) => over.isEmpty
        ? child
        : DecoratedBox(
            position: DecorationPosition.background,
            decoration: BoxDecoration(
              color: Ax.of(context).colors.ghost.fill,
              borderRadius: BorderRadius.circular(AxRadius.key),
            ),
            child: child,
          ),
  );
}

/// After how long sessions are set aside by themselves, in Settings.
class AsideChoice extends StatefulWidget {
  const AsideChoice(this.store, {super.key});
  final HostStore store;
  @override
  State<AsideChoice> createState() => _AsideChoiceState();
}

class _AsideChoiceState extends State<AsideChoice> {
  /// 0: never; null: the host has not said.
  int? _days;
  String? _problem;

  @override
  void initState() {
    super.initState();
    unawaited(_does(() async => (await widget.store.asideAfter()) ?? 0));
  }

  Future<void> _does(Future<int> Function() f) async {
    try {
      final days = await f();
      if (mounted) {
        setState(() {
          _days = days;
          _problem = null;
        });
      }
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, days = _days;
    return Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('Set old sessions aside', style: t.type.uiMedium),
              Text(
                'Without a word in all that time. Not what is pinned, at work, not seen, or has a '
                'copy of its folder.',
                style: t.type.label.ink(c.ink3),
              ),
              if (_problem case final p?)
                Semantics(
                  liveRegion: true,
                  child: Text(visible(p), style: t.type.label.ink(c.faultText)),
                ),
            ],
          ),
        ),
        const SizedBox(width: 16),
        if (days != null)
          AxSelect<int>(
            label: 'Set old sessions aside',
            named: false,
            items: [
              const AxMenuItem(0, 'Never'),
              for (final d in {7, 14, 30, if (days > 0) days}.toList()..sort())
                AxMenuItem(d, d == 1 ? 'After a day' : 'After $d days'),
            ],
            value: days,
            onChanged: (v) => unawaited(
              _does(() async {
                await widget.store.setAsideAfter(v == 0 ? null : v);
                return v;
              }),
            ),
          ),
      ],
    );
  }
}

/// What was done last, and the key that undoes it, for a while. It covers nothing.
class UndoLine extends StatelessWidget {
  const UndoLine(this.desk, this.undone, {super.key});
  final Desk desk;
  final Undone undone;
  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return MouseRegion(
      onEnter: (_) => desk.hold(true),
      onExit: (_) => desk.hold(false),
      child: Focus(
        canRequestFocus: false,
        skipTraversal: true,
        onFocusChange: desk.hold,
        child: Padding(
          padding: const EdgeInsets.only(left: AxSpace.row),
          child: Row(
            children: [
              Expanded(
                child: Semantics(
                  liveRegion: true,
                  child: Text(
                    undone.words,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: t.type.label.ink(c.ink2),
                  ),
                ),
              ),
              const SizedBox(width: 8),
              AxButton(
                label: 'Undo',
                shortcut: Keymap.of(context).labelOf(Command.undo),
                // Its word is not cut, however large it is.
                size: math.max(28, MediaQuery.textScalerOf(context).scale(13) * 1.5),
                onPressed: () => unawaited(desk.undo()),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
