import 'package:axiom/host/host_store.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/host/session_model.dart';
import 'package:axiom/shell/goes_on.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/ui/controls.dart';
import 'package:axiom/ui/prefs.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'shot.dart';

class Host extends HostStore {
  Host() : super(paths: HostPaths('/nonexistent'), binary: null, spawn: false) {
    phase = HostPhase.connected;
    harnesses = const [
      HarnessInfo('claude', 'Claude Code', program: '/bin/claude', access: Access.values),
    ];
  }
  final calls = <List<Object?>>[];
  bool forgets = false;
  Object? failure;
  @override
  Future<Continued> goOn(
    String session,
    String agent,
    String run, {
    required String key,
    bool anew = false,
  }) async {
    calls.add([session, agent, run, key, if (anew) 'anew']);
    if (failure case final f?) throw f;
    return forgets && !anew ? const Continued(null, anew: true) : const Continued('r_new');
  }

  @override
  Future<void> open(String id) async => calls.add(['open', id]);
  @override
  void seen(String session, String agent) {}

  void says(List<Waits> all) {
    needs = all;
    needsKnown = true;
    notifyListeners();
  }

  void gone() {
    phase = HostPhase.unreachable;
    needsKnown = false;
    notifyListeners();
  }

  void back() {
    phase = HostPhase.connected;
    notifyListeners();
  }
}

Waits w(
  String agent, {
  Need need = Need.asks,
  String request = 'q',
  int at = 1,
  String session = 's',
  String title = 'Rename the secret project',
  String? run,
  bool snoozed = false,
  String question = '',
}) => Waits(
  session,
  title,
  agent.toLowerCase(),
  agent,
  need == Need.asks ? request : '',
  need == Need.asks ? 'asks to run a command' : '',
  'rm -rf secret',
  at,
  need: need,
  run: run,
  snoozed: snoozed,
  question: question,
);

SessionModel cut() {
  var n = 0;
  Event e(Body b) => Event(++n, n, b);
  return SessionModel('s')..apply([
    e(const SessionCreated('Fix the cache', '/home/me/project')),
    e(
      const AgentAdded(
        'a',
        'Lead',
        Execution(harness: 'claude', model: 'claude-opus-5-5'),
        null,
        access: Access.ask,
      ),
    ),
    e(const RunStarted('r', 'a')),
    e(const AgentStateChanged('a', AgentPhase.running)),
    e(const ItemStarted('p', 'r', 'a', ItemKind.prompt, '', null)),
    e(const ItemEnded('p', Outcome.completed, 'Make the cache forget.', null)),
    e(const ItemStarted('i', 'r', 'a', ItemKind.prose, '', null)),
    e(const ItemEnded('i', Outcome.interrupted, 'I will run the tests first.', null)),
    e(const RunEnded('r', Outcome.interrupted, 'the host ended meanwhile')),
    e(const AgentStateChanged('a', AgentPhase.paused)),
  ]);
}

Future<void> settled(WidgetTester t) async {
  await t.pump(const Duration(milliseconds: 100));
  await t.pump(const Duration(milliseconds: 700));
}

Future<Host> shell(
  WidgetTester t, {
  SessionModel? session,
  Size size = const Size(1100, 760),
  AxTheme theme = const AxTheme(),
}) async {
  final s = Host()..current = session;
  addTearDown(s.dispose);
  final prefs = ValueNotifier(const Prefs());
  addTearDown(prefs.dispose);
  await mount(
    t,
    PrefsScope(prefs, child: Shell(s)),
    size: size,
    dpr: 1,
    theme: theme,
  );
  return s;
}

Finder key(String label) => find.byWidgetPredicate((w) => w is AxButton && w.label == label);

void main() {
  testWidgets('what was cut short goes on from its own conversation, once', (t) async {
    final s = await shell(t, session: cut());
    await settled(t);
    await snap(t, 'cut-short');
    await t.tap(key('Continue'));
    await t.pump();
    await settled(t);
    await t.tap(key('Continue'));
    await settled(t);
    expect(s.calls.length, 2);
    expect(s.calls[0], s.calls[1], reason: 'one run has one name');
    expect(s.calls[0].take(3), ['s', 'a', 'r']);
    // It goes on: there is nothing to go on with any more.
    s.current!.apply(const [
      Event(11, 11, RunStarted('r2', 'a', why: Why.continued)),
      Event(12, 12, ItemStarted('p2', 'r2', 'a', ItemKind.prompt, 'Axiom', null)),
      Event(13, 13, ItemEnded('p2', Outcome.completed, 'Your last turn was cut short.', null)),
      Event(14, 14, RunStopping('r2')),
    ]);
    await settled(t);
    expect(key('Continue'), findsNothing);
    expect(s.current!.unknown, 0);
    await snap(t, 'cut-short-goes-on');
  });

  testWidgets('one that forgot what was said does not pretend to go on', (t) async {
    final s = await shell(t, session: cut());
    s.forgets = true;
    await settled(t);
    await t.tap(key('Continue'));
    await settled(t);
    expect(find.text('Claude Code does not have what was said before.'), findsOneWidget);
    await snap(t, 'cut-short-forgot');
    await t.tap(key('Begin again with your last message'));
    await settled(t);
    expect(s.calls.last.last, 'anew');
    // What goes wrong is said where it was pressed.
    s.failure = const Failed(1, 'busy', 'the agent is at work');
    await t.tap(key('Begin again with your last message'));
    await settled(t);
    expect(find.text('the agent is at work'), findsOneWidget);
  });

  testWidgets('what was cut short is in the list, and all go on after one yes', (t) async {
    final s = await shell(t, session: cut());
    s.says([
      w('Ada', session: 's2', need: Need.cut, run: 'r5', title: 'Other work'),
      w('Ben', session: 's3', need: Need.cut, run: 'r6', title: 'Third'),
      w('Cleo', session: 's4', need: Need.failed, title: 'Fourth'),
    ]);
    await settled(t);
    expect(find.text('Ada was cut short'), findsOneWidget);
    await snap(t, 'needs-cut');
    await t.tap(find.descendant(of: find.byType(ListView), matching: key('Continue')).first);
    await settled(t);
    expect(s.calls.single.take(3), ['s2', 'ada', 'r5']);
    s.calls.clear();
    // Its program has forgotten: what can be done is said where it is.
    s.forgets = true;
    await t.tap(find.descendant(of: find.byType(ListView), matching: key('Continue')).first);
    await settled(t);
    expect(s.calls.last, ['open', 's2']);
    s
      ..forgets = false
      ..calls.clear();
    await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await t.sendKeyEvent(LogicalKeyboardKey.keyK);
    await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await settled(t);
    await t.enterText(find.byType(EditableText).last, 'continue all');
    await settled(t);
    await t.testTextInput.receiveAction(TextInputAction.done);
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await settled(t);
    expect(s.calls, isEmpty, reason: 'it asks once');
    expect(find.byType(AllGoOn), findsOneWidget);
    await snap(t, 'needs-cut-all');
    await t.tap(key('Continue all'));
    await settled(t);
    expect([for (final c in s.calls) c.take(3).join(' ')], ['s2 ada r5', 's3 ben r6']);
    expect(find.byType(AllGoOn), findsNothing);
  });

  for (final (name, theme) in [
    ('light', const AxTheme(colors: AxColors.light)),
    ('dark', const AxTheme()),
  ]) {
    testWidgets('it fits a small window and large text: $name', (t) async {
      final s = Host()..current = cut();
      addTearDown(s.dispose);
      final prefs = ValueNotifier(const Prefs());
      addTearDown(prefs.dispose);
      await mount(
        t,
        PrefsScope(prefs, child: Shell(s)),
        size: const Size(760, 520),
        dpr: 1,
        theme: theme,
        textScale: 2,
      );
      s
        ..forgets = true
        ..says([
          w('Ada', session: 's2', need: Need.cut, run: 'r5', title: 'Other work'),
          w('Ben', session: 's3', need: Need.cut, run: 'r6', title: 'Third'),
        ]);
      await settled(t);
      // The list has no room beside it: how many there are is said over the display.
      expect(find.bySemanticsLabel('2 stopped, open the first'), findsOneWidget);
      await t.tap(key('Continue'));
      await settled(t);
      expect(key('Begin again with your last message'), findsOneWidget);
      await t.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await t.sendKeyEvent(LogicalKeyboardKey.keyK);
      await t.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await settled(t);
      await t.enterText(find.byType(EditableText).last, 'continue all');
      await settled(t);
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await settled(t);
      expect(find.byType(AllGoOn), findsOneWidget);
      await snap(t, 'cut-small-$name');
      final asked = find.textContaining('and asks you first');
      expect(
        t.renderObject<RenderParagraph>(asked).didExceedMaxLines,
        isFalse,
        reason: 'what a yes means is read to its end',
      );
      // The Enter that chose it, held down or pressed twice, is no yes.
      await t.sendKeyEvent(LogicalKeyboardKey.enter);
      await settled(t);
      expect(s.calls.where((c) => c.first != 's'), isEmpty);
      expect(find.byType(AllGoOn), findsNothing);
    });
  }

  testWidgets('a turn an agent began by itself says so', (t) async {
    final m = cut()
      ..apply(const [
        Event(11, 11, RunStarted('r2', 'a', why: Why.itself)),
        Event(12, 12, AgentStateChanged('a', AgentPhase.running)),
        Event(13, 13, ItemStarted('i2', 'r2', 'a', ItemKind.prose, '', null)),
        Event(14, 14, ItemEnded('i2', Outcome.completed, 'The build has ended well.', null)),
      ]);
    await shell(t, session: m);
    await settled(t);
    expect(find.text('Went on by itself'), findsOneWidget);
    await snap(t, 'goes-on-by-itself');
  });
}
