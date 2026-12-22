import 'dart:async';

import 'package:axiom/host/filled.dart';
import 'package:axiom/host/proto.dart';
import 'package:axiom/patterns/composer.dart';
import 'package:axiom/shell/handed.dart';
import 'package:axiom/shell/new_session.dart';
import 'package:axiom/shell/shell.dart';
import 'package:axiom/shell/start.dart';
import 'package:axiom/ui/tokens.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'agents_test.dart' show Asked, key, settled, working;
import 'keys_test.dart' show chord, ctrl;
import 'shot.dart';

/// Words that a terminal hands to the window (`axiom open --prompt`).
void main() {
  Future<Asked> shell(WidgetTester t) async {
    final s = Asked()
      ..current = working()
      ..connections = const [key];
    addTearDown(s.dispose);
    await mount(t, Shell(s), size: const Size(1100, 760));
    await settled(t);
    return s;
  }

  final box = find.descendant(of: find.byType(Composer), matching: find.byType(EditableText));
  String written(WidgetTester t) => t.widget<EditableText>(box).controller.text;
  Future<void> press(WidgetTester t, String label) async {
    await t.tap(find.text(label));
    await settled(t);
  }

  /// What would begin something, of all that was asked of the host.
  Iterable<Object?> begun(Asked s) =>
      s.calls.map((c) => c.first).where(const {'create', 'add', 'prompt'}.contains);

  testWidgets('they stand in the box of a new session, it is said where they are from, and nothing '
      'is sent', (t) async {
    final s = await shell(t);
    s.onFilled!('/me/web', const Filled('Fix the cache.\n\nThen test it.', hidden: 3));
    await t.pump();
    await t.pump();
    expect(find.byType(StartPage), findsOneWidget);
    expect(written(t), 'Fix the cache.\n\nThen test it.');
    expect(find.text('Filled in from outside. Read it before you send it.'), findsOneWidget);
    expect(find.text('3 characters that cannot be seen were taken out.'), findsOneWidget);
    expect(find.textContaining('web'), findsWidgets);
    // A key that was meant for something else sends nothing.
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pump();
    expect(begun(s), isEmpty);
    await t.pump(AxMotion.settle);
    await snap(t, 'handed');
    expect(begun(s), isEmpty);
    // Changed, they are from outside all the same; taken out, they are not there.
    await t.enterText(box, 'Fix the cache, please.');
    await settled(t);
    expect(find.textContaining('Filled in from outside'), findsOneWidget);
    await press(t, 'Clear');
    expect(written(t), isEmpty);
    expect(find.byType(HandedNote), findsNothing);
  });

  testWidgets('what its person was writing stays until they say so, and comes back', (t) async {
    final s = await shell(t);
    await chord(t, [ctrl, LogicalKeyboardKey.keyN]);
    await t.enterText(box, 'My own words');
    await settled(t);
    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    expect(written(t), 'My own words');
    expect(find.text('More was handed in from outside, for web.'), findsOneWidget);
    expect(find.text('From outside'), findsOneWidget);
    await snap(t, 'handed-more');
    await press(t, 'Ignore');
    expect((written(t), find.byType(HandedNote).evaluate().length), ('My own words', 0));

    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    await press(t, 'Put mine aside');
    expect(written(t), 'From outside');
    expect(find.textContaining('Filled in from outside'), findsOneWidget);
    await press(t, 'Back to mine');
    expect((written(t), find.byType(HandedNote).evaluate().length), ('My own words', 0));

    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    await press(t, 'Add to mine');
    expect(written(t), 'My own words\n\nFrom outside');
    expect(find.textContaining('Filled in from outside'), findsOneWidget);
    expect(begun(s), isEmpty);
  });

  testWidgets('what is taken out and undone is said to be of outside again, and held', (t) async {
    final s = await shell(t);
    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    await press(t, 'Clear');
    expect(find.byType(HandedNote), findsNothing);
    await t.tap(box);
    await settled(t);
    await t.sendKeyDownEvent(ctrl);
    await t.sendKeyEvent(LogicalKeyboardKey.keyZ);
    await t.sendKeyUpEvent(ctrl);
    await t.pump();
    expect(written(t), 'From outside');
    expect(find.textContaining('Filled in from outside'), findsOneWidget);
    expect(t.widget<Composer>(find.byType(Composer)).ready, isFalse);
  });

  testWidgets('taken out at once, its person\'s own words can be sent', (t) async {
    final s = await shell(t);
    s.onFilled!('/me/web', const Filled('From outside', hidden: 3));
    await t.pump();
    await t.pump();
    await t.tap(find.text('Clear'));
    await t.enterText(box, 'Mine');
    await settled(t);
    expect(t.widget<Composer>(find.byType(Composer)).ready, isTrue);
    s.onFilled!('/me/web', const Filled('More'));
    await settled(t);
    await press(t, 'Add to mine');
    expect(find.textContaining('taken out'), findsNothing, reason: 'nothing was, of these');
  });

  testWidgets('what comes while a session is started waits for its person', (t) async {
    final s = await shell(t);
    await chord(t, [ctrl, LogicalKeyboardKey.keyN]);
    await t.enterText(box, 'My own words');
    await settled(t);
    final gate = s.gate = Completer<void>();
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await settled(t);
    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    await press(t, 'Put mine aside');
    expect(written(t), 'My own words', reason: 'it is being sent');
    gate.complete();
    await settled(t);
    await settled(t);
    expect(s.calls.where((c) => c.first == 'prompt').single.last, 'My own words');
    await chord(t, [ctrl, LogicalKeyboardKey.keyN]);
    expect((written(t), find.text('Put mine aside').evaluate().length), ('', 0));
    await press(t, 'Fill it in');
    expect(written(t), 'From outside');
    expect(find.text('Clear'), findsOneWidget, reason: 'nothing was put aside');
  });

  testWidgets('with its person\'s words come the folder and what it may do there', (t) async {
    final s = await shell(t);
    s.folders = const [FolderInfo('f1', '/me/web', access: Access.work)];
    await chord(t, [ctrl, LogicalKeyboardKey.keyN]);
    await t.enterText(box, 'My own words');
    await settled(t);
    StartDraft d() => t.widget<StartPage>(find.byType(StartPage)).draft;
    final was = (d().folder.text, d().access);
    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    await press(t, 'Put mine aside');
    expect((d().folder.text, d().access), ('/me/web', Access.work));
    await press(t, 'Back to mine');
    expect((written(t), d().folder.text, d().access), ('My own words', was.$1, was.$2));
  });

  testWidgets('there is room for it in a small window with large text', (t) async {
    final say = TextEditingController(text: 'mine'), folder = TextEditingController();
    final h = Handed(say, folder)..take('/me/${'long' * 30}', Filled('From outside ' * 40));
    addTearDown(() {
      h.dispose();
      say.dispose();
      folder.dispose();
    });
    await mount(
      t,
      Center(
        child: ListenableBuilder(listenable: h, builder: (_, _) => HandedNote(h)),
      ),
      size: const Size(420, 700),
      textScale: 2,
      dpr: 1,
    );
    expect(t.takeException(), isNull);
    h.replace();
    await settled(t);
    expect(find.text('Back to mine'), findsOneWidget);
  });

  testWidgets('while nobody looks at the window they cannot be sent', (t) async {
    final s = await shell(t);
    addTearDown(() => t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed));
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    s.onFilled!('/me/web', const Filled('From outside'));
    await settled(t);
    await settled(t);
    bool ready() => t.widget<Composer>(find.byType(Composer)).ready!;
    // It would be ready with words of its person's.
    expect(ready(), isFalse);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await t.pump();
    expect(ready(), isFalse);
    await t.pump(AxMotion.settle);
    await t.pump();
    expect(ready(), isTrue);
  });

  test('nothing that its person wrote is lost', () {
    final say = TextEditingController(text: 'mine'), folder = TextEditingController(text: '/a');
    final h = Handed(say, folder)
      ..take('/b', const Filled('one'))
      ..add();
    expect(h.hasMine, isTrue);
    h.clear();
    expect((say.text, h.hasMine), ('mine', false));
    // Added to, and then replaced.
    h
      ..take('/b', const Filled('one'))
      ..add()
      ..take('/c', const Filled('two'))
      ..replace()
      ..clear();
    expect((say.text, folder.text), ('mine', '/a'));
    // Written after the other was sent, and changed for what was put aside.
    h
      ..take('/b', const Filled('one'))
      ..replace();
    say.clear();
    say.text = 'mine too';
    h.clear();
    expect((say.text, h.aside), ('mine', 'mine too'));
    h.clear();
    expect((say.text, h.aside), ('mine too', 'mine'));
    // Put aside twice, both are there.
    h
      ..take('/b', const Filled('one'))
      ..replace()
      ..clear();
    expect(say.text, 'mine\n\nmine too');
    // Sent with what was added, it is not kept as well.
    h
      ..take('/b', const Filled('one'))
      ..add();
    say.clear();
    expect(HandedNote.of(h), isFalse);
    h.dispose();
    say.dispose();
    folder.dispose();
  });

  test('what was put aside is its person\'s, and not what came before', () {
    final say = TextEditingController(text: 'mine'), folder = TextEditingController(text: '/a');
    final h = Handed(say, folder)
      ..take('/b', const Filled('one', hidden: 1))
      ..replace();
    expect((say.text, folder.text, h.aside, h.hidden, h.held), ('one', '/b', 'mine', 1, true));
    h
      ..take('/c', const Filled('two'))
      ..replace();
    expect((say.text, folder.text, h.aside, h.hidden), ('two', '/c', 'mine', 0));
    // Sent: what was put aside can still be had.
    say.clear();
    expect((h.inside, h.held, h.aside, HandedNote.of(h)), (false, false, 'mine', true));
    h.clear();
    expect((say.text, HandedNote.of(h)), ('mine', false));
    h.dispose();
    say.dispose();
    folder.dispose();
  });
}
