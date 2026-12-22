import 'dart:async';

import 'package:axiom/host/arranged.dart';
import 'package:axiom/host/host_store.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/patterns/session_panel.dart';
import 'package:axiom/shell/sessions.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/status.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'shot.dart';

/// Keeps what is arranged as the host does; the real one is in e2e_test.dart and the host's own tests.
class Hosted extends HostStore {
  Hosted() : super(paths: HostPaths('/nonexistent'), binary: null, spawn: false) {
    phase = HostPhase.connected;
  }
  final rows = <String, Json>{};
  final revisions = <String, int>{};
  final acts = <Json>[];
  final opened = <String>[];

  int? days;
  @override
  Future<int?> asideAfter() async => days;
  @override
  Future<void> setAsideAfter(int? days) async {
    if (no case final words?) {
      no = null;
      throw Failed(0, 'internal', words);
    }
    this.days = days;
  }

  /// Refuses the next one with this.
  String? no;

  /// How long the host takes to answer.
  Duration? slow;

  void add(
    String id,
    String title, {
    String? folder = '/me/web',
    int created = 1,
    bool running = false,
    Json arranged = const {},
  }) => rows[id] = {
    'id': id,
    'title': title,
    'workspace': folder,
    'created': created,
    'updated': DateTime.now().millisecondsSinceEpoch - created * 3700000,
    'last_seq': 1,
    'running': running,
    ...arranged,
  };
  void show() {
    sessions = [for (final j in rows.values) SessionInfo.decode(j)];
    notifyListeners();
  }

  static const _desk = ['pinned', 'place', 'aside', 'snoozed_at', 'snoozed_until'];

  @override
  Future<void> open(String id) async => opened.add(id);

  @override
  Future<void> unseen(String session) async {
    acts.add({'unseen': session});
    if (no case final words?) {
      no = null;
      throw Failed(0, 'bad_request', words);
    }
  }

  @override
  Future<void> rename(String session, String title) async {
    acts.add({'title': title, 'session': session});
    rows[session]!['title'] = title.isEmpty ? 'first name' : title;
    show();
  }

  @override
  Future<List<Before>> arrange(List<String> sessions, Json act) async {
    acts.add({'sessions': sessions, ...act});
    if (slow case final d?) await Future<void>.delayed(d);
    if (no case final words?) {
      no = null;
      throw Failed(0, 'busy', words);
    }
    List<Before> of(Iterable<String> ids, void Function(Json r, String id) f) => [
      for (final id in ids)
        () {
          final r = rows[id]!;
          final was = {
            for (final k in _desk)
              if (r[k] != null) k: r[k],
          };
          f(r, id);
          return Before(id, revisions.update(id, (n) => n + 1, ifAbsent: () => 1), was);
        }(),
    ];
    void clear(Json r) => ['aside', 'snoozed_at', 'snoozed_until'].forEach(r.remove);
    final before = switch (act['do']) {
      'pin' => of(sessions, (r, _) {
        clear(r);
        r['pinned'] = true;
        r['place'] = '${rows.values.where((x) => x['pinned'] == true).length}';
      }),
      'unpin' => of(sessions, (r, _) => r.remove('pinned')),
      'place' => of(sessions, (r, _) {
        final after = act['after'];
        r['place'] = after == null ? '0' : '${rows[after]!['place']}5';
      }),
      'aside' => of(sessions, (r, _) {
        clear(r);
        r['aside'] = 5;
      }),
      'snooze' => of(sessions, (r, _) {
        clear(r);
        r['snoozed_at'] = 5;
        r['snoozed_until'] = act['until'];
      }),
      'back' || 'wake' => of(sessions, (r, _) => clear(r)),
      _ => () {
        final all = [for (final b in act['before']! as List<Object?>) Before.decode(b! as Json)];
        if (all.any((b) => revisions[b.session] != b.revision)) {
          throw const Failed(0, 'busy', 'it has been arranged otherwise since');
        }
        return of(all.map((b) => b.session), (r, id) {
          _desk.forEach(r.remove);
          r.addAll(all.firstWhere((b) => b.session == id).was);
        });
      }(),
    };
    show();
    return before;
  }
}

const x = Execution(harness: 'dsh', model: 'claude-opus-5-5');

SessionModel opened(String id, String title) => SessionModel(id)
  ..apply([
    Event(1, 1, SessionCreated(title, '/me/web')),
    const Event(2, 2, AgentAdded('a', 'Builder', x, null, access: Access.ask)),
  ]);

Waits waits(String session, Need need, {bool snoozed = false}) => Waits(
  session,
  'Write the guide',
  'a',
  'Builder',
  'q$session',
  'asks to run',
  'make',
  DateTime.now().millisecondsSinceEpoch - 200000,
  need: need,
  snoozed: snoozed,
);

void main() {
  final monday = DateTime(2026, 12, 21, 14, 20);
  setUp(() => Desk.now = () => monday);
  tearDown(() => Desk.now = DateTime.now);

  Hosted some() => Hosted()
    ..add('a', 'Fix the parser', created: 4)
    ..add('b', 'Queue backpressure', created: 3)
    ..add('c', 'Write the guide', folder: '/me/docs', created: 2)
    ..add('d', 'Token rotation', created: 1)
    ..show();

  Future<void> window(WidgetTester t, HostStore s, {Size size = const Size(1100, 760)}) async {
    await mount(t, Shell(s), size: size);
    await t.pump();
  }

  Finder row(String title) => find.ancestor(
    of: find.textContaining(title, findRichText: true),
    matching: find.byType(SessionLine),
  );
  Future<TestGesture> hover(WidgetTester t, Finder f) async {
    final g = await t.createGesture(kind: PointerDeviceKind.mouse);
    await g.addPointer(location: Offset.zero);
    await g.moveTo(t.getCenter(f));
    await t.pump();
    addTearDown(g.removePointer);
    return g;
  }

  Future<void> choose(WidgetTester t, String title, String item) async {
    await t.tap(row(title), buttons: kSecondaryButton);
    await t.pumpAndSettle();
    await t.tap(find.bySemanticsLabel(item));
    await t.pumpAndSettle();
  }

  Future<void> ctrl(WidgetTester t, LogicalKeyboardKey k) async {
    await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await t.sendKeyEvent(k);
    await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await t.pumpAndSettle();
  }

  testWidgets('what can be done with a session is a key away, and in its menu', (t) async {
    final s = some()..current = opened('a', 'Fix the parser');
    await window(t, s);
    // The key is there under the hand.
    expect(find.bySemanticsLabel('More for Queue backpressure'), findsNothing);
    await hover(t, row('Queue'));
    await t.tap(find.bySemanticsLabel('More for Queue backpressure'));
    await t.pumpAndSettle();
    for (final w in ['Rename…', 'Pin to the top', 'Snooze…', 'Set aside']) {
      expect(find.bySemanticsLabel(w), findsOneWidget);
    }
    await snap(t, 'sessions-menu');
    await t.tap(find.bySemanticsLabel('Snooze…'));
    await t.pumpAndSettle();
    expect(find.text('17:20'), findsOneWidget);
    expect(find.text('Tue 9:00'), findsOneWidget);
    expect(find.text('Mon 9:00'), findsNothing, reason: 'that is today: a week from now');
    expect(find.text('28 Dec 9:00'), findsOneWidget);
    await snap(t, 'sessions-snooze');
    await t.tap(find.bySemanticsLabel('Tomorrow'));
    await t.pumpAndSettle();
    expect(s.acts.single, {
      'sessions': ['b'],
      'do': 'snooze',
      'until': DateTime(2026, 12, 22, 9).millisecondsSinceEpoch,
    });
    expect(row('Queue'), findsNothing, reason: 'folded');
    expect(find.text('Snoozed until Tue 9:00'), findsOneWidget);
    s.dispose();
  });

  testWidgets('the list ends: what is pinned stands first, what is away last', (t) async {
    final until = DateTime.now().add(const Duration(days: 1)).millisecondsSinceEpoch;
    final s = Hosted()
      ..add('a', 'Fix the parser', created: 9, running: true)
      ..add('b', 'Queue backpressure', created: 8)
      ..add('e', 'Read the crash logs', created: 7)
      ..add('c', 'Write the guide', folder: '/me/docs', created: 2)
      ..add('p', 'Release 0.4', created: 1, arranged: const {'pinned': true, 'place': 'm'})
      ..add('q', 'Ideas', folder: '/me/docs', arranged: const {'pinned': true, 'place': 'c'})
      ..add('y', 'Benchmarks', arranged: const {'snoozed_at': 2})
      ..add('z', 'Upgrade the SDK', arranged: {'snoozed_at': 2, 'snoozed_until': until})
      ..add('o', 'Old spike', arranged: const {'aside': 3})
      ..add('n', 'Newer spike', arranged: const {'aside': 9})
      ..show()
      ..current = opened('b', 'Queue backpressure')
      ..needs = [
        waits('c', Need.asks),
        waits('e', Need.finished),
        waits('z', Need.asks, snoozed: true),
        waits('o', Need.finished),
      ];
    await window(t, s, size: const Size(1100, 860));
    // Told apart by what they need, also where a session is not open.
    final hints = {for (final x in s.sessions) x.id: standOf(s, x)};
    expect(hints['c'], (AgentState.asking, 'asks'));
    expect(hints['e'], (AgentState.done, 'finished, not seen'));
    expect(hints['a'], (AgentState.running, 'at work'));
    expect(find.descendant(of: row('guide'), matching: find.byType(AxLamp)), findsOneWidget);
    expect(find.text('Snoozed'), findsOneWidget);
    expect(row('Upgrade'), findsNothing);
    expect(find.byType(NeedsRow), findsNWidgets(2), reason: 'not what was put off, or away');
    expect(sessionOrder(s), ['q', 'p', 'a', 'b', 'e', 'c']);
    await snap(t, 'sessions-list');
    // In the order of the list.
    final places = [
      for (final w in ['Ideas', 'Release', 'Fix the', 'Read the', 'Write the'])
        t.getTopLeft(row(w)).dy,
    ];
    expect(places, [...places]..sort());

    await t.tap(find.bySemanticsLabel('Snoozed, 2'));
    await t.tap(find.bySemanticsLabel('Set aside, 2'));
    await t.pumpAndSettle();
    await t.scrollUntilVisible(row('Old spike'), 80, scrollable: find.byType(Scrollable).first);
    final away = [
      for (final w in ['Upgrade', 'Benchmarks', 'Newer', 'Old']) t.getTopLeft(row(w)).dy,
    ];
    expect(away, [...away]..sort());
    expect(find.semantics.byPredicate((n) => n.hint.contains('back ')), findsOne);
    await snap(t, 'sessions-away');
    expect(sessionOrder(s).length, 6, reason: 'keys go to none that is away');
    s.dispose();
  });

  testWidgets('what is open is in sight wherever it stands', (t) async {
    final s = some();
    s.rows['b']!['aside'] = 4;
    s
      ..show()
      ..current = opened('b', 'Queue backpressure')
      ..notifyListeners();
    await window(t, s);
    expect(find.byType(SessionPanel), findsOneWidget);
    expect(
      t.getTopLeft(find.byType(SessionPanel)).dy,
      greaterThan(t.getTopLeft(find.text('Set aside')).dy),
    );
    s.dispose();
  });

  testWidgets('of many that are set aside, some are shown and more with a press', (t) async {
    final s = Hosted()..add('a', 'Here');
    for (var i = 0; i < 50; i++) {
      s.add('o$i', 'Old $i', arranged: {'aside': 100 - i});
    }
    s.show();
    await window(t, s, size: const Size(1100, 2400));
    await t.tap(find.bySemanticsLabel('Set aside, 50'));
    await t.pumpAndSettle();
    expect(row('Old '), findsNWidgets(20));
    await t.tap(find.bySemanticsLabel('Show 20 more'));
    await t.pumpAndSettle();
    expect(row('Old '), findsNWidgets(40));
    await t.tap(find.bySemanticsLabel('Show 10 more'));
    await t.pumpAndSettle();
    expect(row('Old '), findsNWidgets(50));
    s.dispose();
  });

  testWidgets('a name is written in its place', (t) async {
    final s = some()..current = opened('a', 'Fix the parser');
    await window(t, s);
    await choose(t, 'Queue', 'Rename…');
    expect(find.byType(NameField), findsOneWidget);
    await snap(t, 'sessions-rename');
    await t.enterText(find.byType(NameField), 'Backpressure');
    await t.testTextInput.receiveAction(TextInputAction.done);
    await t.pumpAndSettle();
    expect(s.acts.single, {'title': 'Backpressure', 'session': 'b'});
    expect(row('Backpressure'), findsOneWidget);
    // Escape leaves it, and the same again is not said.
    for (final (words, key) in [('No', true), ('Backpressure', false)]) {
      await choose(t, 'Backpressure', 'Rename…');
      await t.enterText(find.byType(NameField), words);
      key
          ? await t.sendKeyEvent(LogicalKeyboardKey.escape)
          : await t.testTextInput.receiveAction(TextInputAction.done);
      await t.pumpAndSettle();
      expect(find.byType(NameField), findsNothing);
    }
    expect(s.acts.length, 1);
    // F2 is of the open one, whose name is written where it stands; a press elsewhere keeps it.
    await t.sendKeyEvent(LogicalKeyboardKey.f2);
    await t.pumpAndSettle();
    expect(
      find.descendant(of: find.byType(SessionPanel), matching: find.byType(NameField)),
      findsOneWidget,
    );
    await t.enterText(find.byType(NameField), 'Parser');
    await t.tapAt(const Offset(700, 300));
    await t.pumpAndSettle();
    expect(s.acts.last, {'title': 'Parser', 'session': 'a'});
    // Without the sidebar, in the bar over the conversation, where it can also be pressed.
    await ctrl(t, LogicalKeyboardKey.keyB);
    await t.tap(find.bySemanticsLabel('Fix the parser'));
    await t.pumpAndSettle();
    expect(find.byType(NameField), findsOneWidget);
    expect(t.takeException(), isNull);
    await snap(t, 'sessions-rename-bar');
    s.dispose();
  });

  testWidgets('by the keyboard alone', (t) async {
    final s = some();
    for (final (i, id) in ['a', 'b', 'd'].indexed) {
      s.rows[id]!.addAll({'pinned': true, 'place': '${i + 1}'});
    }
    s
      ..show()
      ..current = opened('c', 'Write the guide');
    await window(t, s);
    Future<void> to(String title) async {
      for (var i = 0; i < 40; i++) {
        final c = FocusManager.instance.primaryFocus?.context;
        final at = c?.findAncestorWidgetOfExactType<SessionLine>();
        if (at?.view.title == title && c!.findAncestorWidgetOfExactType<AxButton>() == null) return;
        await t.sendKeyEvent(LogicalKeyboardKey.tab);
        await t.pump();
      }
      fail('$title is not reached');
    }

    Future<void> alt(LogicalKeyboardKey k) async {
      await t.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
      await t.sendKeyEvent(k);
      await t.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
      await t.pumpAndSettle();
    }

    await to('Queue backpressure');
    await alt(LogicalKeyboardKey.arrowUp);
    expect(sessionOrder(s).take(3), ['b', 'a', 'd']);
    expect(find.text('Moved to 1 of 3'), findsOneWidget);
    await alt(LogicalKeyboardKey.arrowUp);
    expect(s.acts.length, 1, reason: 'it is the first');
    await alt(LogicalKeyboardKey.arrowDown);
    await alt(LogicalKeyboardKey.arrowDown);
    expect(sessionOrder(s).take(3), ['a', 'd', 'b']);
    // One slip of the hand, undone at once. The row has the keyboard still.
    await ctrl(t, LogicalKeyboardKey.keyZ);
    expect(sessionOrder(s).take(3), ['a', 'b', 'd']);
    expect(find.text('Undo'), findsNothing);
    // Its menu, and what is chosen in it.
    await to('Queue backpressure');
    await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await t.sendKeyEvent(LogicalKeyboardKey.f10);
    await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await t.pumpAndSettle();
    // The last is another kind of thing: it deletes, and asks first.
    await t.sendKeyEvent(LogicalKeyboardKey.end);
    await t.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pumpAndSettle();
    expect(s.acts.last['do'], 'aside');
    expect(s.rows['b']!['aside'], isNotNull);
    // A row that has the keyboard is the one F2 names.
    await to('Token rotation');
    await t.sendKeyEvent(LogicalKeyboardKey.f2);
    await t.pumpAndSettle();
    expect(t.widget<NameField>(find.byType(NameField)).id, 'd');
    s.dispose();
  });

  testWidgets('what was done is undone for a while, and together', (t) async {
    final s = some()..current = opened('c', 'Write the guide');
    await window(t, s);
    await choose(t, 'Fix the', 'Set aside');
    expect(find.text('Set aside'), findsNWidgets(2), reason: 'the group, and what was done');
    await choose(t, 'Queue', 'Set aside');
    expect(find.text('2 set aside'), findsOneWidget);
    expect(find.text('1'), findsNothing);
    await snap(t, 'sessions-undo');
    await t.tap(find.text('Undo'));
    await t.pumpAndSettle();
    expect(s.sessions.where((x) => x.arranged.away), isEmpty);
    expect(find.text('Undo'), findsNothing);

    // It goes after a while, but not from under the hand.
    await choose(t, 'Fix the', 'Set aside');
    final g = await hover(t, find.text('Undo'));
    await t.pump(const Duration(seconds: 20));
    expect(find.text('Undo'), findsOneWidget);
    await g.moveTo(const Offset(700, 300));
    await t.pump(const Duration(seconds: 7));
    expect(find.text('Undo'), findsOneWidget);
    await t.pump(const Duration(seconds: 2));
    expect(find.text('Undo'), findsNothing);
    // Then the key is nobody's.
    final n = s.acts.length;
    await ctrl(t, LogicalKeyboardKey.keyZ);
    expect(s.acts.length, n);

    // While something is being written the key is the field's.
    await choose(t, 'Queue', 'Set aside');
    await t.tap(find.byType(EditableText).first);
    await t.pump();
    final m = s.acts.length;
    await ctrl(t, LogicalKeyboardKey.keyZ);
    expect(s.acts.length, m);
    // What somebody else has changed is not put back, and that is said.
    s.revisions['b'] = 99;
    await t.tap(find.text('Undo'));
    await t.pumpAndSettle();
    expect(find.text('Not undone: it has been arranged otherwise since'), findsOneWidget);
    s.dispose();
  });

  testWidgets('what the host refuses is said in its words', (t) async {
    final s = some()
      ..current = opened('c', 'Write the guide')
      ..no = 'an agent is still at work in it';
    s.rows['d']!['running'] = true;
    s.show();
    await window(t, s);
    await choose(t, 'Fix the', 'Set aside');
    expect(find.text('Not set aside: an agent is still at work in it'), findsOneWidget);
    expect(find.text('Undo'), findsNothing);
    // What is known here is not offered.
    await t.tap(row('Token'), buttons: kSecondaryButton);
    await t.pumpAndSettle();
    expect(find.text('It is at work'), findsOneWidget);
    s.dispose();
  });

  testWidgets('what was seen is marked as not seen', (t) async {
    final s = some()
      ..current = opened('c', 'Write the guide')
      ..needs = [waits('b', Need.finished)];
    await window(t, s);
    await choose(t, 'Fix the', 'Mark as not seen');
    expect(s.acts.single, {'unseen': 'a'});
    s.no = 'nothing has come to an end here';
    await choose(t, 'Fix the', 'Mark as not seen');
    expect(find.text('Not marked: nothing has come to an end here'), findsOneWidget);
    // It waits already.
    await t.tap(row('Queue'), buttons: kSecondaryButton);
    await t.pumpAndSettle();
    expect(find.bySemanticsLabel('Mark as not seen'), findsNothing);
    s.dispose();
  });

  testWidgets('a pinned one is dragged to another place', (t) async {
    final s = some();
    for (final (i, id) in ['a', 'b', 'd'].indexed) {
      s.rows[id]!.addAll({'pinned': true, 'place': '${i + 1}'});
    }
    s
      ..show()
      ..current = opened('c', 'Write the guide');
    await window(t, s);
    final g = await t.startGesture(t.getCenter(row('Fix the')), kind: PointerDeviceKind.mouse);
    await g.moveBy(const Offset(0, 12));
    await t.pump();
    await g.moveTo(t.getCenter(row('Token')));
    await t.pump();
    await snap(t, 'sessions-drag');
    await g.up();
    await t.pumpAndSettle();
    expect(sessionOrder(s).take(3), ['b', 'd', 'a']);
    expect(find.text('Moved to 3 of 3'), findsOneWidget);
    expect(s.opened, isEmpty);
    s.dispose();
  });

  testWidgets('in a narrow window it is the same, and undone in the bar', (t) async {
    final s = some()..current = opened('c', 'Write the guide');
    await window(t, s, size: const Size(760, 620));
    await t.tap(find.bySemanticsLabel('Sessions'));
    await t.pumpAndSettle();
    // A menu in a panel: what is pressed in it is not outside the panel.
    await choose(t, 'Fix the', 'Set aside');
    expect(s.acts.single['do'], 'aside');
    expect(row('Queue'), findsOneWidget, reason: 'the list is still open');
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.pumpAndSettle();
    expect(find.text('Undo'), findsOneWidget);
    await snap(t, 'sessions-narrow');
    await t.tap(find.text('Undo'));
    await t.pumpAndSettle();
    expect(s.sessions.where((x) => x.arranged.away), isEmpty);
    s.dispose();
  });

  testWidgets('light, and with large text, nothing overflows', (t) async {
    final s = some()..current = opened('c', 'Write the guide');
    s.rows['a']!.addAll({'pinned': true, 'place': '1'});
    s
      ..show()
      ..needs = [waits('a', Need.failed)];
    await mount(
      t,
      Shell(s),
      size: const Size(900, 700),
      theme: const AxTheme(colors: AxColors.light),
      textScale: 1.4,
    );
    await t.pump();
    await choose(t, 'Queue', 'Set aside');
    await t.tap(row('Token'), buttons: kSecondaryButton);
    await t.pumpAndSettle();
    expect(t.takeException(), isNull);
    await snap(t, 'sessions-light-large');
    s.dispose();
  });

  testWidgets('a rule sets old sessions aside, and the row says that it did', (t) async {
    final s = some()..current = opened('c', 'Write the guide');
    s.rows['d']!.addAll({'aside': 3, 'aside_why': 'after 14 days'});
    s.show();
    await window(t, s);
    await ctrl(t, LogicalKeyboardKey.keyB);
    await ctrl(t, LogicalKeyboardKey.keyB);
    await t.tap(find.bySemanticsLabel('Settings'));
    await t.pumpAndSettle();
    final choice = find.byType(AsideChoice);
    await t.ensureVisible(choice);
    await t.pumpAndSettle();
    expect(find.descendant(of: choice, matching: find.text('Never')), findsOneWidget);
    Future<void> say(String was, String now) async {
      await t.tap(find.descendant(of: choice, matching: find.text(was)));
      await t.pumpAndSettle();
      await t.tap(find.text(now).last);
      await t.pumpAndSettle();
    }

    await say('Never', 'After 14 days');
    expect(s.days, 14);
    await snap(t, 'sessions-rule');
    s.no = 'no room';
    await say('After 14 days', 'After 30 days');
    expect(find.text('no room'), findsOneWidget);
    expect(find.descendant(of: choice, matching: find.text('After 14 days')), findsOneWidget);
    await say('After 14 days', 'Never');
    expect(s.days, null);
    await t.tap(find.bySemanticsLabel('Set aside, 1'));
    await t.pumpAndSettle();
    await t.tap(row('Token'), buttons: kSecondaryButton);
    await t.pumpAndSettle();
    expect(find.text('after 14 days'), findsOneWidget);
    s.dispose();
  });

  testWidgets('the open one is named from the list of a narrow window', (t) async {
    final s = some()..current = opened('c', 'Write the guide');
    await window(t, s, size: const Size(760, 520));
    await t.tap(find.bySemanticsLabel('Sessions'));
    await t.pumpAndSettle();
    final more = find.descendant(of: find.byType(SessionPanel), matching: find.byType(SessionMore));
    await t.tap(more);
    await t.pumpAndSettle();
    await t.tap(find.bySemanticsLabel('Rename…'));
    await t.pumpAndSettle();
    expect(find.byType(NameField), findsOneWidget);
    await t.enterText(find.byType(NameField), 'Guide');
    await t.testTextInput.receiveAction(TextInputAction.done);
    await t.pumpAndSettle();
    expect(s.acts.single, {'title': 'Guide', 'session': 'c'});
    s.dispose();
  });

  testWidgets('moved twice before the host has answered, it is two places on', (t) async {
    final s = some();
    for (final (i, id) in ['a', 'b', 'd'].indexed) {
      s.rows[id]!.addAll({'pinned': true, 'place': '${i + 1}'});
    }
    s
      ..show()
      ..slow = const Duration(milliseconds: 40);
    final said = <String?>[];
    final d = Desk(s, say: said.add);
    unawaited(d.move('a', 1));
    unawaited(d.move('a', 1));
    await t.pump(const Duration(milliseconds: 40));
    await t.pump(const Duration(milliseconds: 40));
    expect(sessionOrder(s).take(3), ['b', 'd', 'a']);
    expect(said.nonNulls, isEmpty);
    // And undone in one.
    unawaited(d.undo());
    await t.pump(const Duration(milliseconds: 40));
    expect(sessionOrder(s).take(3), ['a', 'b', 'd']);
    d.dispose();
    s.dispose();
  });

  testWidgets('at 200 %, in the smallest window, nothing overflows', (t) async {
    final s = some()..current = opened('c', 'Write the guide');
    s.rows['a']!.addAll({'pinned': true, 'place': '1'});
    s.rows['d']!.addAll({'snoozed_at': 1});
    s
      ..show()
      ..needs = [waits('a', Need.failed)];
    await mount(t, Shell(s), size: const Size(760, 520), textScale: 2);
    await t.pump();
    await t.tap(find.bySemanticsLabel('Sessions'));
    await t.pumpAndSettle();
    expect(t.takeException(), isNull);
    await snap(t, 'sessions-200-list');
    await t.scrollUntilVisible(row('Queue'), 60, scrollable: find.byType(Scrollable).first);
    await choose(t, 'Queue', 'Set aside');
    expect(t.takeException(), isNull);
    final undo = find.text('Undo'), key = find.ancestor(of: undo, matching: find.byType(AxButton));
    expect(t.getSize(undo).height, lessThan(t.getSize(key).height), reason: 'the word is whole');
    await t.scrollUntilVisible(
      find.bySemanticsLabel('Snoozed, 1'),
      60,
      scrollable: find.byType(Scrollable).first,
    );
    await t.tap(find.bySemanticsLabel('Snoozed, 1'));
    await t.pumpAndSettle();
    await t.scrollUntilVisible(row('Token'), 60, scrollable: find.byType(Scrollable).first);
    await t.tap(row('Token'), buttons: kSecondaryButton);
    await t.pumpAndSettle();
    expect(t.takeException(), isNull);
    await snap(t, 'sessions-200-menu');
    s.dispose();
  });

  test('a time to come is said as short as it can be', () {
    final now = DateTime(2026, 12, 21, 14, 20);
    expect(whenOf(DateTime(2026, 12, 21, 17, 5), now), '17:05');
    expect(whenOf(DateTime(2026, 12, 22, 9), now), 'Tue 9:00');
    expect(whenOf(DateTime(2026, 12, 27, 9), now), 'Sun 9:00');
    expect(whenOf(DateTime(2026, 12, 28, 9), now), '28 Dec');
    expect(whenOf(DateTime(2027, 1, 3, 9), now), '3 Jan 2027');
  });
}
